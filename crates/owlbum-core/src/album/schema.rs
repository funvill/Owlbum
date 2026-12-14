//! The album database's schema and its migrations (docs/02-data.md,
//! "Schema").
//!
//! `PRAGMA user_version` holds the schema version, starting at 1. Each
//! migration is a numbered SQL script compiled into the program. Opening runs
//! every script newer than the file's version, the version bump, and (for a
//! new database) the first `meta` rows, all in one transaction: a failure
//! leaves the file as it was.

use rusqlite::{Connection, TransactionBehavior};

use crate::album::sqlite_error;
use crate::error::AppResult;
use crate::text;

/// One numbered migration script.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    /// The schema version the script brings the database to. Versions start
    /// at 1 and go up by one.
    pub version: u32,
    /// The SQL, run as one batch.
    pub sql: &'static str,
}

/// Every migration, in order. Add the next script at the end; never edit
/// one that has shipped.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: include_str!("migrations/0001_initial.sql"),
    },
    Migration {
        version: 2,
        sql: include_str!("migrations/0002_notes_take_description.sql"),
    },
    Migration {
        version: 3,
        sql: include_str!("migrations/0003_exif_overrides.sql"),
    },
    Migration {
        version: 4,
        sql: include_str!("migrations/0004_taggers.sql"),
    },
    Migration {
        version: 5,
        sql: include_str!("migrations/0005_label_tagger_index.sql"),
    },
    Migration {
        version: 6,
        sql: include_str!("migrations/0006_tag_options_hash.sql"),
    },
    Migration {
        version: 7,
        sql: include_str!("migrations/0007_fields.sql"),
    },
    Migration {
        version: 8,
        sql: include_str!("migrations/0008_travel.sql"),
    },
    Migration {
        version: 9,
        sql: include_str!("migrations/0009_regions.sql"),
    },
    Migration {
        version: 10,
        sql: include_str!("migrations/0010_face_vectors.sql"),
    },
];

/// The newest schema version this program knows.
pub const CURRENT_VERSION: u32 = latest(MIGRATIONS);

const fn latest(migrations: &[Migration]) -> u32 {
    match migrations.last() {
        Some(m) => m.version,
        None => 0,
    }
}

/// What opening found about the schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaState {
    /// The schema is current. `from` is the version the file had before this
    /// open: 0 for a new database, equal to `version` when nothing ran.
    Current {
        /// The schema version now.
        version: u32,
        /// The schema version before this open.
        from: u32,
    },
    /// The file was made by a newer Owlbum. Nothing was written; the album
    /// must open view-only (#4: "This album was last used by a newer
    /// Owlbum.").
    Newer {
        /// The file's schema version.
        version: u32,
    },
}

/// Facts written to `meta` when a database is created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAlbumMeta {
    /// A UUID made at creation. It names the album in thumbnail keys.
    pub album_id: String,
    /// Milliseconds since the Unix epoch, as decimal text.
    pub created_at: String,
    /// The version of the Owlbum that made the database.
    pub created_by: String,
}

impl NewAlbumMeta {
    /// Fresh facts for an album made now by this program.
    pub fn now() -> Self {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        Self {
            album_id: uuid::Uuid::new_v4().to_string(),
            created_at: ms.to_string(),
            created_by: crate::app::version().version,
        }
    }
}

/// Reads `PRAGMA user_version`.
pub fn version(conn: &Connection) -> AppResult<u32> {
    conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .map(|v| u32::try_from(v).unwrap_or(u32::MAX))
        .map_err(sqlite_error(text::album::OPENING_DATABASE))
}

/// Brings the schema up to date with [`MIGRATIONS`].
pub fn migrate(conn: &mut Connection) -> AppResult<SchemaState> {
    migrate_with(conn, MIGRATIONS, NewAlbumMeta::now)
}

/// Brings the schema up to date with `migrations`. `meta` is asked for the
/// first `meta` rows only when the database is new (version 0).
///
/// A file whose version is newer than the last migration is left untouched
/// and reported as [`SchemaState::Newer`].
pub fn migrate_with(
    conn: &mut Connection,
    migrations: &[Migration],
    meta: impl FnOnce() -> NewAlbumMeta,
) -> AppResult<SchemaState> {
    let known = latest(migrations);
    let from = version(conn)?;
    if from > known {
        return Ok(SchemaState::Newer { version: from });
    }
    if from == known {
        return Ok(SchemaState::Current {
            version: from,
            from,
        });
    }

    let what = if from == 0 {
        text::album::CREATING_DATABASE
    } else {
        text::album::UPGRADING_DATABASE
    };
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sqlite_error(what))?;
    // Another program may have migrated between the read above and the
    // write lock; read again inside the transaction.
    let from = version(&tx)?;
    if from > known {
        return Ok(SchemaState::Newer { version: from });
    }
    for m in migrations.iter().filter(|m| m.version > from) {
        tx.execute_batch(m.sql).map_err(sqlite_error(what))?;
    }
    if from == 0 {
        let meta = meta();
        for (key, value) in [
            ("album_id", meta.album_id),
            ("created_at", meta.created_at),
            ("created_by", meta.created_by),
        ] {
            tx.execute(
                "INSERT OR IGNORE INTO meta (key, value) VALUES (?1, ?2)",
                (key, value),
            )
            .map_err(sqlite_error(what))?;
        }
    }
    tx.pragma_update(None, "user_version", known)
        .map_err(sqlite_error(what))?;
    tx.commit().map_err(sqlite_error(what))?;
    Ok(SchemaState::Current {
        version: known,
        from,
    })
}

/// Reads one `meta` value.
pub fn meta(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    use rusqlite::OptionalExtension;
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .optional()
        .map_err(sqlite_error(text::album::READING_DATABASE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    fn fixed_meta() -> NewAlbumMeta {
        NewAlbumMeta {
            album_id: "00000000-0000-4000-8000-000000000001".into(),
            created_at: "1764000000000".into(),
            created_by: "9.9.9".into(),
        }
    }

    fn table_names(conn: &Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type IN ('table', 'index') AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'search_%' ORDER BY name")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn migrations_are_numbered_from_one_without_gaps() {
        for (i, m) in MIGRATIONS.iter().enumerate() {
            assert_eq!(m.version as usize, i + 1);
        }
        assert_eq!(CURRENT_VERSION, 10);
    }

    #[test]
    fn a_new_database_gets_the_whole_schema_and_its_meta_rows() {
        let mut conn = Connection::open_in_memory().unwrap();
        let state = migrate_with(&mut conn, MIGRATIONS, fixed_meta).unwrap();
        assert_eq!(
            state,
            SchemaState::Current {
                version: 10,
                from: 0
            }
        );
        assert_eq!(version(&conn).unwrap(), 10);
        assert_eq!(
            table_names(&conn),
            [
                "face_refusals",
                "face_vectors",
                "field_values",
                "field_values_field",
                "fields",
                "meta",
                "people",
                "photo_exif_overrides",
                "photo_labels",
                "photo_labels_tagger",
                "photo_people",
                "photos",
                "photos_captured",
                "photos_dir",
                "photos_file_key",
                "photos_thumb_key",
                "regions",
                "regions_person",
                "regions_photo",
                "search",
                "tags",
                "vectors",
            ]
        );
        assert_eq!(
            meta(&conn, "album_id").unwrap().as_deref(),
            Some("00000000-0000-4000-8000-000000000001")
        );
        assert_eq!(
            meta(&conn, "created_at").unwrap().as_deref(),
            Some("1764000000000")
        );
        assert_eq!(meta(&conn, "created_by").unwrap().as_deref(), Some("9.9.9"));
        assert_eq!(meta(&conn, "nope").unwrap(), None);
    }

    #[test]
    fn fresh_meta_has_a_v4_uuid_this_version_and_a_millisecond_time() {
        let m = NewAlbumMeta::now();
        let id = uuid::Uuid::parse_str(&m.album_id).unwrap();
        assert_eq!(id.get_version_num(), 4);
        assert_eq!(m.created_by, crate::app::version().version);
        let ms: u128 = m.created_at.parse().unwrap();
        assert!(ms > 1_700_000_000_000, "{ms}");
        assert_ne!(NewAlbumMeta::now().album_id, m.album_id);
    }

    #[test]
    fn a_current_database_is_left_alone() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, MIGRATIONS, fixed_meta).unwrap();
        let state = migrate_with(&mut conn, MIGRATIONS, || panic!("not asked")).unwrap();
        assert_eq!(
            state,
            SchemaState::Current {
                version: 10,
                from: 10
            }
        );
    }

    #[test]
    fn later_migrations_run_in_order_and_keep_the_meta_rows() {
        const NEXT: &[Migration] = &[
            MIGRATIONS[0],
            MIGRATIONS[1],
            MIGRATIONS[2],
            MIGRATIONS[3],
            MIGRATIONS[4],
            MIGRATIONS[5],
            MIGRATIONS[6],
            MIGRATIONS[7],
            MIGRATIONS[8],
            MIGRATIONS[9],
            Migration {
                version: 11,
                sql: "ALTER TABLE photos ADD COLUMN extra TEXT;",
            },
        ];
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, MIGRATIONS, fixed_meta).unwrap();
        let state = migrate_with(&mut conn, NEXT, || panic!("not asked")).unwrap();
        assert_eq!(
            state,
            SchemaState::Current {
                version: 11,
                from: 10
            }
        );
        conn.prepare("SELECT extra FROM photos").unwrap();
        assert_eq!(
            meta(&conn, "album_id").unwrap().as_deref(),
            Some("00000000-0000-4000-8000-000000000001")
        );
    }

    #[test]
    fn a_failing_migration_changes_nothing() {
        const BROKEN: &[Migration] = &[
            MIGRATIONS[0],
            Migration {
                version: 2,
                sql: "CREATE TABLE fine (x); THIS IS NOT SQL;",
            },
        ];
        let mut conn = Connection::open_in_memory().unwrap();
        let e = migrate_with(&mut conn, BROKEN, fixed_meta).unwrap_err();
        assert_eq!(e.code, ErrorCode::Internal);
        assert_eq!(version(&conn).unwrap(), 0);
        assert!(table_names(&conn).is_empty(), "{:?}", table_names(&conn));
    }

    #[test]
    fn a_newer_database_is_reported_and_not_written() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, MIGRATIONS, fixed_meta).unwrap();
        conn.pragma_update(None, "user_version", 11).unwrap();
        let state = migrate_with(&mut conn, MIGRATIONS, || panic!("not asked")).unwrap();
        assert_eq!(state, SchemaState::Newer { version: 11 });
        assert_eq!(version(&conn).unwrap(), 11);
    }

    #[test]
    fn version_2_folds_each_typed_description_into_the_notes_once() {
        // Owner's feedback, issue 208: Description and Notes are one field.
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, &MIGRATIONS[..1], fixed_meta).unwrap();
        conn.execute_batch(
            "INSERT INTO photos (id, rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                 kind, format, width, height, scan_version, description, notes)
             VALUES (1, 'a.jpg', '', 'a.jpg', 1, 1, 'k1', 't1', 'image', 'jpeg', 1, 1, 1, 'Tower', 'Windy day'),
                    (2, 'b.jpg', '', 'b.jpg', 1, 1, 'k2', 't2', 'image', 'jpeg', 1, 1, 1, 'Lighthouse', NULL),
                    (3, 'c.jpg', '', 'c.jpg', 1, 1, 'k3', 't3', 'image', 'jpeg', 1, 1, 1, NULL, 'Only notes'),
                    (4, 'd.jpg', '', 'd.jpg', 1, 1, 'k4', 't4', 'image', 'jpeg', 1, 1, 1, '  ', 'Blank description');
             INSERT INTO tags (photo_id, part, model_id, status, description, made_at)
             VALUES (1, 'describe', 'm', 'done', 'A tall tower', 1);
             INSERT INTO search (rowid, file_name, description, notes)
             VALUES (1, 'a.jpg', 'Tower', 'Windy day'), (2, 'b.jpg', 'Lighthouse', NULL),
                    (3, 'c.jpg', NULL, 'Only notes'), (4, 'd.jpg', '  ', 'Blank description');",
        )
        .unwrap();
        let state = migrate_with(&mut conn, &MIGRATIONS[..2], || panic!("not asked")).unwrap();
        assert_eq!(
            state,
            SchemaState::Current {
                version: 2,
                from: 1
            }
        );
        let rows: Vec<(i64, Option<String>, Option<String>)> = conn
            .prepare("SELECT id, description, notes FROM photos ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            rows,
            [
                (
                    1,
                    None,
                    Some(
                        "Tower

Windy day"
                            .to_owned()
                    )
                ),
                (2, None, Some("Lighthouse".to_owned())),
                (3, None, Some("Only notes".to_owned())),
                (4, None, Some("Blank description".to_owned())),
            ]
        );
        // The folded text is found under notes now; the model's description stays apart.
        let hit = |q: &str| -> Vec<i64> {
            let mut s = conn
                .prepare("SELECT rowid FROM search WHERE search MATCH ?1 ORDER BY rowid")
                .unwrap();
            s.query_map([q], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        assert_eq!(hit("notes:tower"), [1]);
        assert_eq!(hit("notes:lighthouse"), [2]);
        assert!(hit("description:tower").is_empty());
        assert_eq!(hit("tag_description:tall"), [1]);
        assert_eq!(hit("notes:only"), [3], "an untouched entry stays");
        let temp: i64 = conn
            .query_row("SELECT count(*) FROM sqlite_temp_master", [], |r| r.get(0))
            .unwrap();
        assert_eq!(temp, 0, "the migration's own table is gone");
    }

    #[test]
    fn full_text_search_supports_contentless_delete() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, MIGRATIONS, fixed_meta).unwrap();
        conn.execute(
            "INSERT INTO search (rowid, file_name, description, place) VALUES (5, 'beach.jpg', 'Café on the beach', 'Nice')",
            [],
        )
        .unwrap();
        let hit = |q: &str| -> Vec<i64> {
            let mut s = conn
                .prepare("SELECT rowid FROM search WHERE search MATCH ?1")
                .unwrap();
            s.query_map([q], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        assert_eq!(hit("cafe"), [5], "diacritics are removed");
        assert_eq!(hit("be*"), [5], "prefix search");
        conn.execute("DELETE FROM search WHERE rowid = 5", [])
            .unwrap();
        assert!(hit("cafe").is_empty());
    }

    #[test]
    fn deleting_a_photo_removes_its_people_links_tags_vectors_and_labels() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, MIGRATIONS, fixed_meta).unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        conn.execute_batch(
            "INSERT INTO photos (id, rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key, kind, format, width, height, scan_version)
               VALUES (1, 'a/b.jpg', 'a', 'b.jpg', 10, 20, 'fk1:10:x', 'tk', 'image', 'jpeg', 4, 3, 1);
             INSERT INTO people (id, name) VALUES (1, 'Ann');
             INSERT INTO photo_people VALUES (1, 1);
             INSERT INTO tags (photo_id, tagger, tagger_name, model_id, status, made_at)
               VALUES (1, 'describe', 'Description', 'm', 'done', 1);
             INSERT INTO vectors VALUES (1, 'm', 1, x'0000803f');
             INSERT INTO photo_labels (kind, label, photo_id, tagger) VALUES ('keyword', 'sea', 1, 'keywords');
             DELETE FROM photos WHERE id = 1;",
        )
        .unwrap();
        for t in ["photo_people", "tags", "vectors", "photo_labels"] {
            let n: i64 = conn
                .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{t}");
        }
        let people: i64 = conn
            .query_row("SELECT count(*) FROM people", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            people, 1,
            "an unused name is removed by the writer, not by a cascade"
        );
    }

    #[test]
    fn version_9_counts_objects_from_the_rows_already_there() {
        // Issue 330: no photo is tagged again for its counts.
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, &MIGRATIONS[..8], fixed_meta).unwrap();
        conn.execute_batch(
            r#"INSERT INTO photos (id, rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                   kind, format, width, height, scan_version)
               VALUES (1, 'a.jpg', '', 'a.jpg', 1, 1, 'k', 't', 'image', 'jpeg', 4, 3, 1),
                      (2, 'b.jpg', '', 'b.jpg', 1, 1, 'l', 't', 'image', 'jpeg', 4, 3, 1);
               INSERT INTO tags (photo_id, tagger, tagger_name, model_id, status, objects, made_at) VALUES
                 (1, 'describe', 'D', 'old', 'done', '[{"label":"dog","count":9}]', 1),
                 (1, 'describe', 'D', 'new', 'done', '[{"label":"dog","count":3},{"label":"cat","count":1}]', 2),
                 (2, 'describe', 'D', 'new', 'done', 'not json', 2);
               INSERT INTO photo_labels (kind, label, photo_id, tagger) VALUES
                 ('object', 'dog', 1, 'describe'), ('object', 'cat', 1, 'describe'),
                 ('keyword', 'dog', 1, 'keywords'), ('object', 'dog', 2, 'describe');"#,
        )
        .unwrap();
        migrate_with(&mut conn, &MIGRATIONS[..9], || panic!("not asked")).unwrap();
        let got: Vec<String> = conn
            .prepare(
                "SELECT photo_id || ' ' || kind || ' ' || label || ' ' || count FROM photo_labels
                  ORDER BY photo_id, kind DESC, count DESC",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(
            got,
            [
                "1 object dog 3",
                "1 object cat 1",
                "1 keyword dog 1",
                "2 object dog 1"
            ]
        );
    }

    #[test]
    fn version_4_gives_old_parts_rows_to_the_default_taggers() {
        // Issue 283: tags.part becomes tags.tagger with the tagger's name,
        // and each label knows its tagger, with no row tagged again.
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, &MIGRATIONS[..2], fixed_meta).unwrap();
        conn.execute_batch(
            r#"INSERT INTO photos (id, rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                   kind, format, width, height, scan_version)
               VALUES (1, 'a.jpg', '', 'a.jpg', 1, 1, 'k1', 't1', 'image', 'jpeg', 1, 1, 1),
                      (2, 'b.jpg', '', 'b.jpg', 1, 1, 'k2', 't2', 'image', 'jpeg', 1, 1, 1);
               INSERT INTO tags (photo_id, part, model_id, status, description, objects, keywords, error, made_at)
               VALUES (1, 'describe', 'florence2-base-q8', 'done', 'A lake.', '[{"label":"boat","count":2}]', NULL, NULL, 5),
                      (1, 'keywords', 'clip-base-q8', 'done', NULL, NULL, '[{"label":"lake","score":0.5},{"label":"blue","score":0.2}]', NULL, 6),
                      (1, 'keywords', 'clip-large-q8', 'done', NULL, NULL, '[{"label":"pond","score":0.5}]', NULL, 1),
                      (1, 'species', 'hf-birds-c8b21183', 'done', NULL, NULL, '[{"label":"great blue heron","score":0.9}]', NULL, 7),
                      (2, 'describe', 'florence2-base-q8', 'failed', NULL, NULL, NULL, 'Bad.', 8);
               INSERT INTO vectors VALUES (1, 'clip-base-q8', 1, x'0000803f');
               INSERT INTO photo_labels (kind, label, photo_id) VALUES
                 ('object', 'boat', 1), ('keyword', 'lake', 1), ('keyword', 'blue', 1),
                 ('keyword', 'great blue heron', 1), ('keyword', 'red', 2);
               INSERT INTO search (rowid, file_name, keywords) VALUES (1, 'a.jpg', 'lake blue great blue heron');"#,
        )
        .unwrap();
        let state = migrate_with(&mut conn, MIGRATIONS, || panic!("not asked")).unwrap();
        assert_eq!(
            state,
            SchemaState::Current {
                version: 10,
                from: 2
            }
        );
        let all = |sql: &str| -> Vec<String> {
            let mut s = conn.prepare(sql).unwrap();
            s.query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        assert_eq!(
            all("SELECT photo_id || ' ' || tagger || ' ' || tagger_name || ' ' || model_id || ' ' || status
                 FROM tags ORDER BY photo_id, tagger, model_id"),
            [
                "1 describe Description florence2-base-q8 done",
                "1 keywords Keywords clip-base-q8 done",
                "1 keywords Keywords clip-large-q8 done",
                "1 species Species hf-birds-c8b21183 done",
                "2 describe Description florence2-base-q8 failed",
            ]
        );
        assert_eq!(
            all(
                "SELECT photo_id || ' ' || kind || ' ' || label || ' ' || tagger FROM photo_labels
                 ORDER BY photo_id, kind, label, tagger"
            ),
            [
                "1 keyword blue keywords",
                "1 keyword great blue heron species",
                "1 keyword lake keywords",
                "1 object boat describe",
                "2 keyword red colour",
            ],
            "the newest done row of each tagger; the rest is the colour keyword"
        );
        assert_eq!(
            all("SELECT description FROM tags WHERE photo_id = 1 AND tagger = 'describe'"),
            ["A lake."]
        );
        let vectors: i64 = conn
            .query_row("SELECT count(*) FROM vectors", [], |r| r.get(0))
            .unwrap();
        assert_eq!(vectors, 1, "vectors are untouched");
        let hit: i64 = conn
            .query_row(
                "SELECT count(*) FROM search WHERE search MATCH 'heron'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hit, 1, "the search text is untouched");
        // Two taggers may now run one model.
        conn.execute(
            "INSERT INTO tags (photo_id, tagger, tagger_name, model_id, status, made_at)
             VALUES (1, 't-0123456789ab', 'Mine', 'clip-base-q8', 'done', 9)",
            [],
        )
        .unwrap();
    }

    #[test]
    fn version_6_keeps_every_row_with_no_options_hash() {
        // Issue 289: rows made before the hash keep their results and have
        // NULL (which is never current, issue 305).
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, &MIGRATIONS[..5], fixed_meta).unwrap();
        conn.execute_batch(
            "INSERT INTO photos (id, rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                 kind, format, width, height, scan_version)
             VALUES (1, 'a.jpg', '', 'a.jpg', 1, 1, 'k1', 't1', 'image', 'jpeg', 1, 1, 1);
             INSERT INTO tags (photo_id, tagger, tagger_name, model_id, status, description, made_at)
             VALUES (1, 'describe', 'Description', 'florence2-base-q8', 'done', 'A lake.', 5);",
        )
        .unwrap();
        let state = migrate_with(&mut conn, MIGRATIONS, || panic!("not asked")).unwrap();
        assert_eq!(
            state,
            SchemaState::Current {
                version: 10,
                from: 5
            }
        );
        let (description, hash): (String, Option<String>) = conn
            .query_row(
                "SELECT description, options_hash FROM tags WHERE photo_id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(description, "A lake.");
        assert_eq!(hash, None);
    }

    #[test]
    fn person_names_are_unique_ignoring_case() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, MIGRATIONS, fixed_meta).unwrap();
        conn.execute("INSERT INTO people (name) VALUES ('Ann')", [])
            .unwrap();
        assert!(
            conn.execute("INSERT INTO people (name) VALUES ('ANN')", [])
                .is_err()
        );
    }
}
