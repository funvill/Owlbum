//! The album's tagging rows (docs/07-tagging.md, "What is stored"; docs/02-
//! data.md): `tags`, `vectors`, and the derived `photo_labels` and search
//! columns. Rows are keyed by photo, tagger and model, and keep the hash of
//! the tagger's options they were made with (issue 289): a row whose hash
//! is the tagger's is **current**; any other row, including one with NULL
//! (made before the hash, issue 305), stays shown until a new run replaces
//! it, but the photo needs work.
//! Writes run inside a writer transaction; reads take a read-only
//! connection.

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::results::{self, KeywordScore, ObjectCount};
use crate::album::{search, sqlite_error};
use crate::error::AppResult;
use crate::regions::{self, Found};
use crate::text;

/// `tags.status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Done,
    Failed,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Done => "done",
            Status::Failed => "failed",
        }
    }
}

/// One `tags` row, with its vector for a done row of a model that makes
/// vectors.
#[derive(Debug, Clone, PartialEq)]
pub struct TagRow {
    /// The id of the tagger that made it.
    pub tagger: String,
    /// The tagger's name when the row was written (docs/02-data.md,
    /// "Schema"): shown for a tagger this computer does not have.
    pub tagger_name: String,
    pub model_id: String,
    pub status: Status,
    pub description: Option<String>,
    pub objects: Vec<ObjectCount>,
    /// Where the model found its objects (the `regions` table). Not read
    /// back with the row: see [`regions::found`].
    pub found: Vec<Found>,
    pub keywords: Vec<KeywordScore>,
    pub error: Option<String>,
    pub made_at: i64,
    pub vector: Option<Vec<f32>>,
    /// The hash of the options the row was made with
    /// ([`super::tagger::options_hash`]); None for a row made before it.
    pub options_hash: Option<String>,
}

/// A tagger as the album sees it: its id, its model, and the hash of its
/// options now.
pub type Key<'a> = (&'a str, &'a str, &'a str);

impl TagRow {
    /// An empty done row of a tagger and model, to be filled in.
    pub fn done(tagger: &str, tagger_name: &str, model_id: &str, made_at: i64) -> Self {
        Self {
            tagger: tagger.to_owned(),
            tagger_name: tagger_name.to_owned(),
            model_id: model_id.to_owned(),
            status: Status::Done,
            description: None,
            objects: Vec::new(),
            found: Vec::new(),
            keywords: Vec::new(),
            error: None,
            made_at,
            vector: None,
            options_hash: None,
        }
    }

    /// A failed row.
    pub fn failed(
        tagger: &str,
        tagger_name: &str,
        model_id: &str,
        error: &str,
        made_at: i64,
    ) -> Self {
        Self {
            status: Status::Failed,
            error: Some(error.to_owned()),
            ..Self::done(tagger, tagger_name, model_id, made_at)
        }
    }
}

/// The SQL that keeps a photo row (`p`) eligible for tagging inside the
/// scope given as `?1`.
pub const ELIGIBLE: &str = "p.missing = 0 AND p.scan_error IS NULL \
     AND (?1 = '' OR p.rel_dir = ?1 OR substr(p.rel_dir, 1, length(?1) + 1) = ?1 || '/')";

/// Milliseconds since the epoch, now.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn failed(e: rusqlite::Error) -> crate::AppError {
    sqlite_error(text::album::WRITING_DATABASE)(e)
}

/// (tagger, model, options hash) keys as an SQL `VALUES` list.
fn keys_sql(keys: &[Key<'_>]) -> String {
    let q = |s: &str| s.replace('\'', "''");
    keys.iter()
        .map(|(tagger, model, hash)| format!("('{}', '{}', '{}')", q(tagger), q(model), q(hash)))
        .collect::<Vec<_>>()
        .join(",")
}

/// The rows of `tags t` that are current for the keys in `v` (columns
/// `column1` to `column3` of a `VALUES` list).
const CURRENT_FOR_V: &str = "t.tagger = v.column1 AND t.model_id = v.column2 \
     AND (t.options_hash = v.column3)";

/// The other rows that hold the same picture: the same `file_key` and the
/// same dHash.
pub fn copies(conn: &Connection, id: i64) -> AppResult<Vec<i64>> {
    let mut st = conn
        .prepare_cached(
            "SELECT b.id FROM photos a JOIN photos b
               ON b.file_key = a.file_key AND b.id != a.id
              AND json_extract(b.analysis, '$.dhash') = json_extract(a.analysis, '$.dhash')
             WHERE a.id = ?1 AND json_extract(a.analysis, '$.dhash') IS NOT NULL
             ORDER BY b.id",
        )
        .map_err(failed)?;
    let ids = st
        .query_map([id], |r| r.get(0))
        .map_err(failed)?
        .collect::<Result<Vec<i64>, _>>()
        .map_err(failed)?;
    Ok(ids)
}

/// The photo's file key: it names the picture a result is about.
pub fn file_key(conn: &Connection, id: i64) -> AppResult<Option<String>> {
    conn.query_row("SELECT file_key FROM photos WHERE id = ?1", [id], |r| {
        r.get(0)
    })
    .optional()
    .map_err(failed)
}

/// Whether a photo has a current row for the tagger and model: one made
/// with options of hash `hash`, or before the hash. With no `hash`, any row.
pub fn has_current(
    conn: &Connection,
    id: i64,
    tagger: &str,
    model: &str,
    hash: Option<&str>,
) -> AppResult<bool> {
    conn.query_row(
        "SELECT 1 FROM tags WHERE photo_id = ?1 AND tagger = ?2 AND model_id = ?3
           AND (?4 IS NULL OR options_hash = ?4)",
        params![id, tagger, model, hash],
        |_| Ok(()),
    )
    .optional()
    .map(|r| r.is_some())
    .map_err(failed)
}

fn insert(tx: &Transaction<'_>, id: i64, row: &TagRow) -> AppResult<()> {
    let objects =
        (!row.objects.is_empty()).then(|| serde_json::to_string(&row.objects).unwrap_or_default());
    let keywords = (!row.keywords.is_empty())
        .then(|| serde_json::to_string(&row.keywords).unwrap_or_default());
    tx.execute(
        "INSERT OR REPLACE INTO tags (photo_id, tagger, tagger_name, model_id, status, description,
                                      objects, keywords, error, made_at, options_hash)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            id,
            row.tagger,
            row.tagger_name,
            row.model_id,
            row.status.as_str(),
            row.description,
            objects,
            keywords,
            row.error,
            row.made_at,
            row.options_hash
        ],
    )
    .map_err(failed)?;
    regions::replace_found(tx, id, (&row.tagger, &row.model_id), &row.found)?;
    match &row.vector {
        Some(v) if row.status == Status::Done => {
            tx.execute(
                "INSERT OR REPLACE INTO vectors (photo_id, model_id, dim, vector) VALUES (?1, ?2, ?3, ?4)",
                params![id, row.model_id, v.len() as i64, results::vector_bytes(v)],
            )
            .map_err(failed)?;
        }
        _ => {
            // The vector belongs to the model and the picture: another
            // tagger's done row on the same model keeps it.
            tx.execute(
                "DELETE FROM vectors WHERE photo_id = ?1 AND model_id = ?2
                   AND NOT EXISTS (SELECT 1 FROM tags WHERE photo_id = ?1 AND model_id = ?2
                                     AND tagger != ?3 AND status = 'done')",
                params![id, row.model_id, row.tagger],
            )
            .map_err(failed)?;
        }
    }
    Ok(())
}

/// The tagger id in `photo_labels` of the objects a person drew or renamed.
const PERSON: &str = "person";

/// Rewrites a photo's `photo_labels` from the newest done row of each
/// tagger (its keywords and its objects, each label with its tagger) and
/// its colour keyword (from its analysis; owner's feedback on 0.2.0, issue
/// 236), and its search entry.
pub fn relabel(tx: &Transaction<'_>, id: i64) -> AppResult<()> {
    tx.execute("DELETE FROM photo_labels WHERE photo_id = ?1", [id])
        .map_err(failed)?;
    crate::organise::colour_word::label(tx, id)?;
    let newest: Vec<(String, Option<String>, Option<String>, String)> = {
        let mut st = tx
            .prepare_cached(
                "SELECT tagger, keywords, objects, model_id FROM (
                   SELECT tagger, keywords, objects, model_id,
                          row_number() OVER (PARTITION BY tagger ORDER BY made_at DESC) AS n
                     FROM tags WHERE photo_id = ?1 AND status = 'done')
                  WHERE n = 1",
            )
            .map_err(failed)?;
        st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(failed)?
            .collect::<Result<_, _>>()
            .map_err(failed)?
    };
    let insert = |kind: &str, label: &str, tagger: &str, count: i64| {
        tx.execute(
            "INSERT OR IGNORE INTO photo_labels (kind, label, photo_id, tagger, count)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
            params![kind, label, id, tagger, count],
        )
        .map(|_| ())
        .map_err(failed)
    };
    for (tagger, keywords, objects, model) in newest {
        for (kind, json) in [("keyword", keywords), ("object", objects)] {
            let mut labels: Vec<(String, i64)> = json
                .and_then(|j| serde_json::from_str::<Vec<serde_json::Value>>(&j).ok())
                .unwrap_or_default()
                .iter()
                .filter_map(|v| {
                    let count = v["count"].as_i64().unwrap_or(1).max(1);
                    Some((v["label"].as_str()?.to_lowercase(), count))
                })
                .collect();
            if kind == "object" {
                let stored: Vec<ObjectCount> = labels
                    .drain(..)
                    .map(|(label, count)| ObjectCount {
                        label,
                        count: u32::try_from(count).unwrap_or(u32::MAX),
                    })
                    .collect();
                labels = crate::regions::counted(tx, id, (&tagger, &model), &stored)?
                    .into_iter()
                    .map(|o| (o.label, i64::from(o.count)))
                    .collect();
            }
            for (label, count) in labels {
                insert(kind, &label, &tagger, count)?;
            }
        }
    }
    for o in crate::regions::drawn(tx, id)? {
        insert("object", &o.label, PERSON, i64::from(o.count))?;
    }
    search::reindex(tx, id)
}

/// Writes a photo's new rows, and the same rows for every copy that has no
/// current row for that tagger and model (a copy's row made with other
/// options is replaced too); keeps labels and search in step. Answers every
/// photo written to.
pub fn write(tx: &Transaction<'_>, id: i64, rows: &[TagRow]) -> AppResult<Vec<i64>> {
    write_inner(tx, id, rows, false)
}

/// A user-forced run replaces this tagger's result on existing exact copies too.
pub fn write_forced(tx: &Transaction<'_>, id: i64, rows: &[TagRow]) -> AppResult<Vec<i64>> {
    write_inner(tx, id, rows, true)
}

fn write_inner(tx: &Transaction<'_>, id: i64, rows: &[TagRow], force: bool) -> AppResult<Vec<i64>> {
    let exists: bool = tx
        .query_row("SELECT 1 FROM photos WHERE id = ?1", [id], |_| Ok(()))
        .optional()
        .map_err(failed)?
        .is_some();
    if !exists {
        return Ok(Vec::new());
    }
    let mut touched = vec![id];
    let twins = copies(tx, id)?;
    for row in rows {
        insert(tx, id, row)?;
        for &c in &twins {
            if force
                || !has_current(
                    tx,
                    c,
                    &row.tagger,
                    &row.model_id,
                    row.options_hash.as_deref(),
                )?
            {
                insert(tx, c, row)?;
                if !touched.contains(&c) {
                    touched.push(c);
                }
            }
        }
    }
    for &t in &touched {
        relabel(tx, t)?;
    }
    Ok(touched)
}

/// Gives a photo every row a copy of it has and it lacks, with no model run.
/// For a tagger in `active`, "lacks" means no current row, and only a copy's
/// current row is taken. Answers the (tagger, model) pairs it took.
pub fn take_from_copies(
    tx: &Transaction<'_>,
    id: i64,
    active: &[Key<'_>],
) -> AppResult<Vec<(String, String)>> {
    let mut taken = Vec::new();
    for c in copies(tx, id)? {
        let pairs: Vec<(String, String, Option<String>)> = {
            let mut st = tx
                .prepare_cached(
                    "SELECT tagger, model_id, options_hash FROM tags WHERE photo_id = ?1",
                )
                .map_err(failed)?;
            st.query_map([c], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(failed)?
                .collect::<Result<_, _>>()
                .map_err(failed)?
        };
        for (tagger, model, hash) in pairs {
            let now = active
                .iter()
                .find(|(t, m, _)| *t == tagger && *m == model)
                .map(|(_, _, h)| *h);
            if now.is_some_and(|h| hash.as_deref().is_some_and(|x| x != h)) {
                // The copy's row was made with other options.
                continue;
            }
            if has_current(tx, id, &tagger, &model, now)? {
                continue;
            }
            tx.execute(
                "INSERT OR REPLACE INTO tags (photo_id, tagger, tagger_name, model_id, status,
                                   description, objects, keywords, error, made_at, options_hash)
                 SELECT ?1, tagger, tagger_name, model_id, status, description, objects, keywords,
                        error, made_at, options_hash
                 FROM tags WHERE photo_id = ?2 AND tagger = ?3 AND model_id = ?4",
                params![id, c, tagger, model],
            )
            .map_err(failed)?;
            // A copy holds the same picture, so its boxes fit as they are.
            let mut found = regions::found(tx, c, (&tagger, &model))?;
            regions::likeness::fill(tx, c, &model, &mut found)?;
            regions::replace_found(tx, id, (&tagger, &model), &found)?;
            tx.execute(
                "INSERT OR REPLACE INTO vectors (photo_id, model_id, dim, vector)
                 SELECT ?1, model_id, dim, vector FROM vectors WHERE photo_id = ?2 AND model_id = ?3",
                params![id, c, model],
            )
            .map_err(failed)?;
            taken.push((tagger, model));
        }
    }
    if !taken.is_empty() {
        relabel(tx, id)?;
    }
    Ok(taken)
}

/// The eligible photos in the scope that have no current row for `tagger`
/// on `model` with options of hash `hash`, in id order.
pub fn needs_work(
    conn: &Connection,
    (tagger, model, hash): Key<'_>,
    scope: &str,
) -> AppResult<Vec<i64>> {
    let mut st = conn
        .prepare(&format!(
            "SELECT p.id FROM photos p WHERE {ELIGIBLE}
               AND NOT EXISTS (SELECT 1 FROM tags t WHERE t.photo_id = p.id AND t.tagger = ?2
                                 AND t.model_id = ?3
                                 AND (t.options_hash = ?4))
             ORDER BY p.id"
        ))
        .map_err(failed)?;
    let ids = st
        .query_map(params![scope, tagger, model, hash], |r| r.get(0))
        .map_err(failed)?
        .collect::<Result<Vec<i64>, _>>()
        .map_err(failed)?;
    Ok(ids)
}

/// For the status: eligible photos, those where every key has a current
/// done row, and those where some key has a current failed row. All zero
/// with no key. A photo whose row was made with other options is neither.
pub fn counts(conn: &Connection, keys: &[Key<'_>], scope: &str) -> AppResult<(u64, u64, u64)> {
    if keys.is_empty() {
        return Ok((0, 0, 0));
    }
    let list = keys_sql(keys);
    let n = keys.len();
    conn.query_row(
        &format!(
            "SELECT count(*),
                    coalesce(sum(done = {n} AND bad = 0), 0),
                    coalesce(sum(bad > 0), 0)
             FROM (SELECT p.id,
                     (SELECT count(*) FROM tags t JOIN (VALUES {list}) v ON {CURRENT_FOR_V}
                       WHERE t.photo_id = p.id AND t.status = 'done') AS done,
                     (SELECT count(*) FROM tags t JOIN (VALUES {list}) v ON {CURRENT_FOR_V}
                       WHERE t.photo_id = p.id AND t.status = 'failed') AS bad
                   FROM photos p WHERE {ELIGIBLE})"
        ),
        params![scope],
        |r| {
            Ok((
                r.get::<_, i64>(0)? as u64,
                r.get::<_, i64>(1)? as u64,
                r.get::<_, i64>(2)? as u64,
            ))
        },
    )
    .map_err(failed)
}

/// Whether one photo is done, failed or neither for the given keys, by
/// its current rows.
pub fn photo_state(conn: &Connection, id: i64, keys: &[Key<'_>]) -> AppResult<(bool, bool)> {
    let mut done = 0;
    let mut bad = false;
    for (tagger, model, hash) in keys {
        let status: Option<String> = conn
            .query_row(
                "SELECT status FROM tags WHERE photo_id = ?1 AND tagger = ?2 AND model_id = ?3
                   AND options_hash = ?4",
                params![id, tagger, model, hash],
                |r| r.get(0),
            )
            .optional()
            .map_err(failed)?;
        match status.as_deref() {
            Some("done") => done += 1,
            Some(_) => bad = true,
            None => {}
        }
    }
    Ok((done == keys.len() && !bad, bad))
}

/// Deletes the failed rows of the keys' taggers and models (whatever their
/// options) for the eligible photos in the scope, and their copies' failed
/// rows. Answers how many photos were cleared.
pub fn retry_failed(tx: &Transaction<'_>, keys: &[Key<'_>], scope: &str) -> AppResult<u64> {
    let mut cleared = std::collections::BTreeSet::new();
    for (tagger, model, _) in keys {
        let ids: Vec<i64> = {
            let mut st = tx
                .prepare(&format!(
                    "SELECT p.id FROM photos p JOIN tags t ON t.photo_id = p.id
                     WHERE {ELIGIBLE} AND t.tagger = ?2 AND t.model_id = ?3 AND t.status = 'failed'"
                ))
                .map_err(failed)?;
            st.query_map(params![scope, tagger, model], |r| r.get(0))
                .map_err(failed)?
                .collect::<Result<_, _>>()
                .map_err(failed)?
        };
        for id in ids {
            let mut all = vec![id];
            all.extend(copies(tx, id)?);
            for a in all {
                let n = tx
                    .execute(
                        "DELETE FROM tags WHERE photo_id = ?1 AND tagger = ?2 AND model_id = ?3
                           AND status = 'failed'",
                        params![a, tagger, model],
                    )
                    .map_err(failed)?;
                if n > 0 && a == id {
                    cleared.insert(a);
                }
            }
        }
    }
    Ok(cleared.len() as u64)
}

/// Regenerate: puts the new sentence into the photo's done row for the
/// tagger and model and every copy's, with a new `made_at`; keeps labels
/// and search in step. Answers the photos written to.
pub fn set_description(
    tx: &Transaction<'_>,
    id: i64,
    (tagger, model): (&str, &str),
    description: &str,
    made_at: i64,
) -> AppResult<Vec<i64>> {
    let mut all = vec![id];
    all.extend(copies(tx, id)?);
    let mut touched = Vec::new();
    for a in all {
        let n = tx
            .execute(
                "UPDATE tags SET description = ?4, made_at = ?5
                 WHERE photo_id = ?1 AND tagger = ?2 AND model_id = ?3 AND status = 'done'",
                params![a, tagger, model, description, made_at],
            )
            .map_err(failed)?;
        if n > 0 {
            relabel(tx, a)?;
            touched.push(a);
        }
    }
    Ok(touched)
}

/// The columns that name a row's tagger and its name, by schema version:
/// before version 4 (an older album read view-only) the part was the
/// tagger and no name was kept.
fn tagger_columns(conn: &Connection) -> AppResult<(&'static str, &'static str)> {
    let version = crate::album::schema::version(conn)?;
    Ok(if version < 4 {
        ("part", "part")
    } else {
        ("tagger", "tagger_name")
    })
}

fn read_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TagRow> {
    let objects: Option<String> = r.get(5)?;
    let keywords: Option<String> = r.get(6)?;
    Ok(TagRow {
        tagger: r.get(0)?,
        tagger_name: r.get(1)?,
        model_id: r.get(2)?,
        status: if r.get::<_, String>(3)? == "done" {
            Status::Done
        } else {
            Status::Failed
        },
        description: r.get(4)?,
        objects: objects
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default(),
        found: Vec::new(),
        keywords: keywords
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default(),
        error: r.get(7)?,
        made_at: r.get(8)?,
        vector: None,
        // Not read: an older album read view-only has no such column.
        options_hash: None,
    })
}

/// The row of one photo for one tagger and model.
pub fn row(conn: &Connection, id: i64, tagger: &str, model: &str) -> AppResult<Option<TagRow>> {
    let (tagger_col, name_col) = tagger_columns(conn)?;
    conn.query_row(
        &format!(
            "SELECT {tagger_col}, {name_col}, model_id, status, description, objects, keywords,
                    error, made_at
             FROM tags WHERE photo_id = ?1 AND {tagger_col} = ?2 AND model_id = ?3"
        ),
        params![id, tagger, model],
        read_row,
    )
    .optional()
    .map_err(failed)
}

/// Every row of one photo, newest first. Reads an older album's rows too
/// (see [`tagger_columns`]).
pub fn rows(conn: &Connection, id: i64) -> AppResult<Vec<TagRow>> {
    let (tagger_col, name_col) = tagger_columns(conn)?;
    let mut st = conn
        .prepare(&format!(
            "SELECT {tagger_col}, {name_col}, model_id, status, description, objects, keywords,
                    error, made_at
             FROM tags WHERE photo_id = ?1 ORDER BY made_at DESC, model_id"
        ))
        .map_err(failed)?;
    let rows = st
        .query_map([id], read_row)
        .map_err(failed)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(failed)?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::album::schema;

    fn db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        schema::migrate(&mut conn).unwrap();
        for (id, path, key, dhash, missing) in [
            (1, "a/lake.jpg", "k1", "00000000000000aa", 0),
            (2, "b/lake copy.jpg", "k1", "00000000000000aa", 0),
            (3, "a/harbour.jpg", "k3", "00000000000000bb", 0),
            (4, "a/gone.jpg", "k4", "00000000000000cc", 1),
            (
                5,
                "c/same key other picture.jpg",
                "k1",
                "00000000000000dd",
                0,
            ),
        ] {
            let (dir, name) = path.rsplit_once('/').unwrap();
            conn.execute(
                "INSERT INTO photos (id, rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                     kind, format, width, height, scan_version, analysis, missing)
                 VALUES (?1, ?2, ?3, ?4, 1, 1, ?5, 't', 'image', 'jpeg', 1, 1, 1, ?6, ?7)",
                params![id, path, dir, name, key, format!(r#"{{"dhash":"{dhash}"}}"#), missing],
            )
            .unwrap();
        }
        conn
    }

    fn done_keywords(tagger: &str, model: &str, words: &[&str]) -> TagRow {
        TagRow {
            keywords: words
                .iter()
                .map(|w| KeywordScore {
                    label: (*w).into(),
                    score: 0.5,
                })
                .collect(),
            vector: Some(vec![0.6, 0.8]),
            options_hash: Some("h".into()),
            ..TagRow::done(tagger, "Keywords", model, 10)
        }
    }

    #[test]
    fn a_result_is_copied_to_copies_with_labels_and_search() {
        let mut conn = db();
        let tx = conn.transaction().unwrap();
        let touched = write(&tx, 1, &[done_keywords("keywords", "m", &["lake", "sky"])]).unwrap();
        tx.commit().unwrap();
        assert_eq!(touched, vec![1, 2], "5 shares the key but not the picture");
        let labels: i64 = conn
            .query_row(
                "SELECT count(*) FROM photo_labels WHERE kind = 'keyword' AND tagger = 'keywords'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(labels, 4);
        let vectors: i64 = conn
            .query_row("SELECT count(*) FROM vectors", [], |r| r.get(0))
            .unwrap();
        assert_eq!(vectors, 2);
        let hit: i64 = conn
            .query_row(
                "SELECT count(*) FROM search WHERE search MATCH 'keywords:lake'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hit, 2);
        assert_eq!(
            needs_work(&conn, ("keywords", "m", "h"), "").unwrap(),
            vec![3, 5]
        );
        assert_eq!(
            needs_work(&conn, ("keywords", "m", "h"), "a").unwrap(),
            vec![3]
        );
        assert_eq!(
            needs_work(&conn, ("mine", "m", "h"), "").unwrap(),
            vec![1, 2, 3, 5],
            "another tagger on the same model has its own rows"
        );
        assert_eq!(
            counts(&conn, &[("keywords", "m", "h")], "").unwrap(),
            (4, 2, 0)
        );
        assert_eq!(counts(&conn, &[], "").unwrap(), (0, 0, 0));
        assert_eq!(rows(&conn, 1).unwrap()[0].tagger_name, "Keywords");
    }

    #[test]
    fn boxes_and_counts_follow_the_rows() {
        let dogs = |n: u32, xs: &[f64]| TagRow {
            objects: vec![ObjectCount {
                label: "dog".into(),
                count: n,
            }],
            found: xs
                .iter()
                .map(|&x| Found {
                    label: "dog".into(),
                    score: Some(0.5),
                    at: crate::regions::Rect {
                        x,
                        y: 0.25,
                        w: 0.25,
                        h: 0.5,
                    },
                    kind: crate::regions::Kind::Object,
                    likeness: None,
                })
                .collect(),
            options_hash: Some("h".into()),
            ..TagRow::done("describe", "Description", "m", 10)
        };
        let key = ("describe", "m");
        let mut conn = db();
        let tx = conn.transaction().unwrap();
        tx.execute("UPDATE photos SET file_key = 'k9' WHERE id = 2", [])
            .unwrap();
        write(&tx, 1, &[dogs(3, &[0.125, 0.5, 0.75])]).unwrap();
        tx.execute("UPDATE photos SET file_key = 'k1' WHERE id = 2", [])
            .unwrap();
        // A copy takes the boxes with the row.
        take_from_copies(&tx, 2, &[]).unwrap();
        let count = |tx: &Transaction<'_>, id: i64| -> i64 {
            tx.query_row(
                "SELECT count FROM photo_labels WHERE photo_id = ?1 AND label = 'dog'",
                [id],
                |r| r.get(0),
            )
            .unwrap()
        };
        for id in [1, 2] {
            let found = regions::found(&tx, id, key).unwrap();
            assert_eq!(found, dogs(3, &[0.125, 0.5, 0.75]).found);
            assert_eq!(count(&tx, id), 3);
        }
        // Tagged again: the new boxes take the old ones' place.
        write(&tx, 1, &[dogs(1, &[0.25])]).unwrap();
        assert_eq!(regions::found(&tx, 1, key).unwrap().len(), 1);
        assert_eq!(count(&tx, 1), 1);
        // A failed run has none.
        write(
            &tx,
            1,
            &[TagRow::failed("describe", "Description", "m", "bad", 11)],
        )
        .unwrap();
        assert!(regions::found(&tx, 1, key).unwrap().is_empty());
    }

    #[test]
    fn a_new_photo_takes_its_copys_rows() {
        let mut conn = db();
        conn.execute("UPDATE photos SET file_key = 'k9' WHERE id = 2", [])
            .unwrap();
        let tx = conn.transaction().unwrap();
        write(&tx, 1, &[done_keywords("keywords", "m", &["lake"])]).unwrap();
        tx.execute("UPDATE photos SET file_key = 'k1' WHERE id = 2", [])
            .unwrap();
        assert_eq!(
            take_from_copies(&tx, 2, &[]).unwrap(),
            vec![("keywords".to_owned(), "m".to_owned())]
        );
        assert!(take_from_copies(&tx, 2, &[]).unwrap().is_empty());
        tx.commit().unwrap();
        assert_eq!(
            row(&conn, 2, "keywords", "m").unwrap().unwrap().keywords[0].label,
            "lake"
        );
    }

    #[test]
    fn failed_rows_count_and_clear_with_their_copies() {
        let mut conn = db();
        let failed = || TagRow {
            options_hash: Some("h".into()),
            ..TagRow::failed("describe", "Description", "d", "bad", 5)
        };
        let tx = conn.transaction().unwrap();
        write(&tx, 1, &[failed()]).unwrap();
        write(&tx, 3, &[failed()]).unwrap();
        tx.commit().unwrap();
        let pair = [("describe", "d", "h")];
        assert_eq!(counts(&conn, &pair, "").unwrap(), (4, 0, 3));
        assert_eq!(photo_state(&conn, 2, &pair).unwrap(), (false, true));
        let tx = conn.transaction().unwrap();
        assert_eq!(retry_failed(&tx, &pair, "a").unwrap(), 2);
        tx.commit().unwrap();
        assert_eq!(counts(&conn, &pair, "").unwrap(), (4, 0, 0));
    }

    /// A done keywords row made with options of hash `hash`.
    fn hashed(words: &[&str], hash: Option<&str>, made_at: i64) -> TagRow {
        TagRow {
            options_hash: hash.map(str::to_owned),
            made_at,
            ..done_keywords("keywords", "m", words)
        }
    }

    #[test]
    fn a_row_made_with_other_options_needs_work_but_stays_until_replaced() {
        // Issue 289. Photo 1 (and its copy 2) were tagged with options "a",
        // photo 3 before the hash, which never counts as current (#305).
        let mut conn = db();
        let tx = conn.transaction().unwrap();
        write(&tx, 1, &[hashed(&["lake"], Some("a"), 10)]).unwrap();
        write(&tx, 3, &[hashed(&["harbour"], None, 10)]).unwrap();
        tx.commit().unwrap();
        let key_a = [("keywords", "m", "a")];
        let key_b = [("keywords", "m", "b")];
        assert_eq!(needs_work(&conn, key_a[0], "").unwrap(), vec![3, 5]);
        assert_eq!(counts(&conn, &key_a, "").unwrap(), (4, 2, 0));
        // The options change to "b": the rows of "a" need work, and so does
        // the row made before the hash.
        assert_eq!(needs_work(&conn, key_b[0], "").unwrap(), vec![1, 2, 3, 5]);
        assert_eq!(counts(&conn, &key_b, "").unwrap(), (4, 0, 0));
        assert_eq!(photo_state(&conn, 1, &key_b).unwrap(), (false, false));
        assert_eq!(photo_state(&conn, 3, &key_b).unwrap(), (false, false));
        assert!(!has_current(&conn, 3, "keywords", "m", Some("b")).unwrap());
        assert!(has_current(&conn, 1, "keywords", "m", Some("a")).unwrap());
        assert!(!has_current(&conn, 1, "keywords", "m", Some("b")).unwrap());
        assert!(has_current(&conn, 1, "keywords", "m", None).unwrap());
        assert_eq!(
            rows(&conn, 1).unwrap()[0].keywords[0].label,
            "lake",
            "the old result stays shown"
        );
        // A copy of 1 with a stale row takes nothing from it.
        let tx = conn.transaction().unwrap();
        assert!(take_from_copies(&tx, 2, &key_b).unwrap().is_empty());
        // Tagging 1 again with "b" replaces its row and its copy's.
        write(&tx, 1, &[hashed(&["pond"], Some("b"), 20)]).unwrap();
        tx.commit().unwrap();
        assert_eq!(needs_work(&conn, key_b[0], "").unwrap(), vec![3, 5]);
        for id in [1, 2] {
            assert_eq!(rows(&conn, id).unwrap()[0].keywords[0].label, "pond");
        }
        let hash: Option<String> = conn
            .query_row(
                "SELECT options_hash FROM tags WHERE photo_id = 2",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hash.as_deref(), Some("b"), "the copy keeps the hash");
        let labels: Vec<String> = conn
            .prepare("SELECT label FROM photo_labels WHERE photo_id = 1 AND tagger = 'keywords'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(labels, ["pond"]);
    }

    #[test]
    fn a_new_photo_takes_a_copys_current_row_with_its_hash() {
        let mut conn = db();
        conn.execute("UPDATE photos SET file_key = 'k9' WHERE id = 2", [])
            .unwrap();
        let tx = conn.transaction().unwrap();
        write(&tx, 1, &[hashed(&["lake"], Some("b"), 10)]).unwrap();
        tx.execute("UPDATE photos SET file_key = 'k1' WHERE id = 2", [])
            .unwrap();
        assert!(
            take_from_copies(&tx, 2, &[("keywords", "m", "c")])
                .unwrap()
                .is_empty(),
            "a row made with other options is not taken"
        );
        assert_eq!(
            take_from_copies(&tx, 2, &[("keywords", "m", "b")]).unwrap(),
            vec![("keywords".to_owned(), "m".to_owned())]
        );
        tx.commit().unwrap();
        assert!(has_current(&conn, 2, "keywords", "m", Some("b")).unwrap());
        assert!(!has_current(&conn, 2, "keywords", "m", Some("c")).unwrap());
    }

    #[test]
    fn two_taggers_on_one_model_keep_their_own_rows_and_labels_and_share_the_vector() {
        let mut conn = db();
        let tx = conn.transaction().unwrap();
        write(&tx, 3, &[done_keywords("keywords", "m", &["harbour"])]).unwrap();
        write(&tx, 3, &[done_keywords("t-0123456789ab", "m", &["boat"])]).unwrap();
        // A failed row of a third tagger on the model leaves the vector.
        write(
            &tx,
            3,
            &[TagRow::failed("t-ffffffffffff", "Other", "m", "bad", 11)],
        )
        .unwrap();
        tx.commit().unwrap();
        let labels: Vec<String> = conn
            .prepare(
                "SELECT tagger || ':' || label FROM photo_labels WHERE photo_id = 3 ORDER BY 1",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(labels, ["keywords:harbour", "t-0123456789ab:boat"]);
        let vectors: i64 = conn
            .query_row("SELECT count(*) FROM vectors WHERE photo_id = 3", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(vectors, 1);
        assert_eq!(rows(&conn, 3).unwrap().len(), 3);
    }

    #[test]
    fn an_older_album_read_view_only_still_gives_its_rows() {
        let mut conn = Connection::open_in_memory().unwrap();
        schema::migrate_with(&mut conn, &schema::MIGRATIONS[..2], || {
            schema::NewAlbumMeta {
                album_id: "x".into(),
                created_at: "1".into(),
                created_by: "t".into(),
            }
        })
        .unwrap();
        conn.execute_batch(
            "INSERT INTO photos (id, rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                 kind, format, width, height, scan_version)
             VALUES (1, 'a.jpg', '', 'a.jpg', 1, 1, 'k', 't', 'image', 'jpeg', 1, 1, 1);
             INSERT INTO tags (photo_id, part, model_id, status, description, made_at)
             VALUES (1, 'describe', 'm', 'done', 'A lake.', 1);",
        )
        .unwrap();
        let r = row(&conn, 1, "describe", "m").unwrap().unwrap();
        assert_eq!(
            (r.tagger.as_str(), r.description.as_deref()),
            ("describe", Some("A lake."))
        );
        assert_eq!(rows(&conn, 1).unwrap().len(), 1);
    }
}
