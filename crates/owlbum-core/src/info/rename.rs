//! A person's name, changed on every photo of the album at once
//! (docs/07-tagging.md, "Changing a person's name"; issue 359).

use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::typed::{clean_name, failed, known_people, name_key, put_people, stored};
use crate::album::{Album, search, undo::Step};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::index::Touched;

/// `album_person_rename`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PersonRenamed {
    /// The name as the album spells it now.
    pub name: String,
    /// How many photos have it changed.
    pub photos: u32,
    #[ts(type = "number")]
    pub revision: u64,
}

/// What a rename changed, for Undo.
#[derive(Debug, Clone, PartialEq)]
pub struct RenameStep {
    from: String,
    to: String,
    /// Each photo's People before.
    pub(crate) people: Vec<(i64, Vec<String>)>,
    /// The faces that had the name: the photo, the face, and its label.
    faces: Vec<(i64, i64, String)>,
    /// The faces said not to be this person, and whether they were already
    /// said not to be the one with the new name.
    refusals: Vec<(i64, String, bool)>,
}

/// Gives the person `from` the name `to`: on every photo, on every face
/// with the name, and on the faces said not to be theirs. When `to` is
/// somebody already, the two become one, in that spelling. One Undo step.
/// The files are not changed.
pub fn rename(album: &Album, from: &str, to: &str) -> AppResult<PersonRenamed> {
    if let Some(message) = album.db().view_only_message() {
        return Err(AppError::new(ErrorCode::ViewOnly, message));
    }
    let to = clean_name(to).ok_or_else(|| AppError::internal("Enter the name of the person."))?;
    let from = from.to_owned();
    let step = album.write_photos(move |tx, touched| change(tx, touched, &from, to))?;
    let (name, photos) = (step.to.clone(), step.people.len());
    let revision = if step.from == step.to {
        album.revision()
    } else {
        album.undo().push(Step::Rename(step));
        album.next_revision()
    };
    Ok(PersonRenamed {
        name,
        photos: u32::try_from(photos).unwrap_or(u32::MAX),
        revision,
    })
}

fn change(
    tx: &Transaction<'_>,
    touched: &mut Touched,
    from: &str,
    to: String,
) -> AppResult<RenameStep> {
    let known = known_people(tx)?;
    let (person, from) = known
        .get(&name_key(from))
        .cloned()
        .ok_or_else(|| AppError::internal("This person is not in the album any more."))?;
    // Another spelling of the same name is a new spelling; somebody else's
    // name keeps the one the album has.
    let same = name_key(&from) == name_key(&to);
    let to = match known.get(&name_key(&to)) {
        Some((_, spelled)) if !same => spelled.clone(),
        _ => to,
    };
    let mut step = RenameStep {
        people: Vec::new(),
        faces: Vec::new(),
        refusals: Vec::new(),
        from,
        to,
    };
    if step.from == step.to {
        return Ok(step);
    }
    let photos: Vec<i64> = tx
        .prepare("SELECT photo_id FROM photo_people WHERE person_id = ?1 ORDER BY photo_id")
        .map_err(failed())?
        .query_map([person], |r| r.get(0))
        .and_then(Iterator::collect)
        .map_err(failed())?;
    // Only where the person is among the photo's People: elsewhere the name
    // of a face does not show (regions/faces.rs, `visible`).
    step.faces = tx
        .prepare(
            "SELECT r.photo_id, r.id, r.label FROM regions r
               JOIN photo_people pp ON pp.photo_id = r.photo_id AND pp.person_id = ?1
              WHERE r.kind = 'face' AND r.label = ?2 COLLATE NOCASE
                AND (r.origin = 'file' OR r.state = 'confirmed')",
        )
        .map_err(failed())?
        .query_map(params![person, step.from], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .and_then(Iterator::collect)
        .map_err(failed())?;
    step.refusals = tx
        .prepare(
            "SELECT f.region_id, f.name, EXISTS (SELECT 1 FROM face_refusals o
                      WHERE o.region_id = f.region_id AND o.name = ?2)
               FROM face_refusals f WHERE f.name = ?1 COLLATE NOCASE",
        )
        .map_err(failed())?
        .query_map(params![step.from, step.to], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .and_then(Iterator::collect)
        .map_err(failed())?;

    if same {
        spell(tx, person, &step.to)?;
    }
    for photo in photos {
        let before = stored(tx, photo)?.map(|s| s.people).unwrap_or_default();
        // Read after `spell`, so the old spelling is put back by hand.
        let before: Vec<String> = before
            .into_iter()
            .map(|n| {
                if same && n == step.to {
                    step.from.clone()
                } else {
                    n
                }
            })
            .collect();
        let mut next: Vec<String> = before
            .iter()
            .filter(|n| **n != step.from && **n != step.to)
            .cloned()
            .collect();
        next.push(step.to.clone());
        put_people(tx, photo, &next)?;
        touched.photo(photo);
        step.people.push((photo, before));
    }
    for (_, face, _) in &step.faces {
        label(tx, *face, &step.to)?;
    }
    for (face, old, _) in &step.refusals {
        tx.execute(
            "DELETE FROM face_refusals WHERE region_id = ?1 AND name = ?2",
            params![face, old],
        )
        .map_err(failed())?;
        refuse(tx, *face, &step.to)?;
    }
    Ok(step)
}

fn spell(tx: &Transaction<'_>, person: i64, name: &str) -> AppResult<()> {
    tx.execute(
        "UPDATE people SET name = ?2 WHERE id = ?1",
        params![person, name],
    )
    .map_err(failed())?;
    Ok(())
}

fn label(tx: &Transaction<'_>, face: i64, name: &str) -> AppResult<()> {
    tx.prepare_cached(
        "UPDATE regions SET label = ?2, person_id = (SELECT id FROM people WHERE name = ?2)
          WHERE id = ?1",
    )
    .map_err(failed())?
    .execute(params![face, name])
    .map_err(failed())?;
    Ok(())
}

fn refuse(tx: &Transaction<'_>, face: i64, name: &str) -> AppResult<()> {
    // The face may be gone: another run of its tagger replaced it.
    tx.prepare_cached(
        "INSERT OR IGNORE INTO face_refusals (region_id, name)
         SELECT id, ?2 FROM regions WHERE id = ?1",
    )
    .map_err(failed())?
    .execute(params![face, name])
    .map_err(failed())?;
    Ok(())
}

/// Gives the person the old name back; answers the photos it wrote.
pub fn restore(album: &Album, step: &RenameStep) -> AppResult<Vec<i64>> {
    let step = step.clone();
    album.write_photos(move |tx, touched| {
        if name_key(&step.from) == name_key(&step.to)
            && let Some((person, _)) = known_people(tx)?.get(&name_key(&step.to))
        {
            spell(tx, *person, &step.from)?;
            // Photos that got the person since have the spelling in their
            // search text too.
            let on: Vec<i64> = tx
                .prepare("SELECT photo_id FROM photo_people WHERE person_id = ?1")
                .map_err(failed())?
                .query_map([person], |r| r.get(0))
                .and_then(Iterator::collect)
                .map_err(failed())?;
            for photo in on {
                search::reindex(tx, photo)?;
            }
        }
        let mut out = Vec::new();
        for (photo, people) in &step.people {
            if stored(tx, *photo)?.is_none() {
                continue;
            }
            put_people(tx, *photo, people)?;
            touched.photo(*photo);
            out.push(*photo);
        }
        for (photo, face, old) in &step.faces {
            // The file's faces may have been read again since.
            let still: bool = tx
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM regions WHERE id = ?1 AND photo_id = ?2
                       AND kind = 'face' AND label = ?3)",
                    params![face, photo, step.to],
                    |r| r.get(0),
                )
                .map_err(failed())?;
            if still {
                label(tx, *face, old)?;
            }
        }
        for (face, old, both) in &step.refusals {
            if !both {
                tx.execute(
                    "DELETE FROM face_refusals WHERE region_id = ?1 AND name = ?2",
                    params![face, step.to],
                )
                .map_err(failed())?;
            }
            refuse(tx, *face, old)?;
        }
        Ok(out)
    })
}
