//! What a person says about a face a tagger found (docs/07-tagging.md,
//! "Faces"; issue 338): whose it is, or that it is not a face. A name joins
//! the photo's People in the same transaction, and both are one Undo step.

use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::corrections::{gone, key};
use super::{Kind, Spot, failed};
use crate::album::{Album, undo::Step};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::info::typed;
use crate::tagging::{store::relabel, tags::ObjectRegion};

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FaceChange {
    /// Whose face it is. A name it had before leaves the photo's People,
    /// unless another face here has it.
    Name { name: String },
    /// Takes the name back, as above.
    Unname,
    /// It is not a face: it goes, and stays away when the photo is looked
    /// at again.
    NotAFace,
}

#[derive(Debug, Clone, PartialEq)]
struct Before {
    origin: String,
    state: String,
    label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FaceStep {
    pub photo: i64,
    face: Spot,
    before: Before,
    /// The photo's People, when the change touched them.
    people: Option<Vec<String>>,
}

/// The face as the page showed it. A face the file names is the file's.
fn read(tx: &Transaction<'_>, photo: i64, shown: &ObjectRegion) -> AppResult<Before> {
    tx.query_row(
        "SELECT origin, state, label FROM regions WHERE photo_id = ?1 AND id = ?2
         AND kind = 'face' AND origin != 'file' AND state != 'removed'
         AND abs(x - ?3) < 0.000001 AND abs(y - ?4) < 0.000001
         AND abs(w - ?5) < 0.000001 AND abs(h - ?6) < 0.000001",
        params![photo, shown.id, shown.x, shown.y, shown.w, shown.h],
        |r| {
            Ok(Before {
                origin: r.get(0)?,
                state: r.get(1)?,
                label: r.get(2)?,
            })
        },
    )
    .optional()
    .map_err(failed)?
    .ok_or_else(gone)
}

/// The name `face` gives the photo alone: None when it has none, or when
/// another face in the photo has it too.
fn only_name(
    tx: &Transaction<'_>,
    photo: i64,
    face: i64,
    before: &Before,
) -> AppResult<Option<String>> {
    let Some(name) = before.label.clone().filter(|_| before.state == "confirmed") else {
        return Ok(None);
    };
    let shared: bool = tx
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM regions WHERE photo_id = ?1 AND id != ?2
               AND kind = 'face' AND label = ?3
               AND (origin = 'file' OR state = 'confirmed') AND state != 'removed')",
            params![photo, face, name],
            |r| r.get(0),
        )
        .map_err(failed)?;
    Ok((!shared).then_some(name))
}

pub fn change(
    album: &Album,
    photo: i64,
    shown: ObjectRegion,
    action: FaceChange,
) -> AppResult<u64> {
    if let Some(message) = album.db().view_only_message() {
        return Err(AppError::new(ErrorCode::ViewOnly, message));
    }
    if !album
        .index()
        .read(|v| u32::try_from(photo).is_ok_and(|id| v.get(id).is_some()))
    {
        return Err(gone());
    }
    let name = match &action {
        FaceChange::Name { name } => Some(
            typed::clean_name(name)
                .ok_or_else(|| AppError::internal("Enter the name of the person."))?,
        ),
        _ => None,
    };
    let step = album.write_photos(move |tx, touched| {
        key(tx, photo)?.ok_or_else(gone)?;
        let before = read(tx, photo, &shown)?;
        let old = only_name(tx, photo, shown.id, &before)?;
        let (people, spelled) = typed::change_people(tx, photo, name.as_deref(), old.as_deref())?;
        let (origin, state, label) = match action {
            FaceChange::Name { .. } => ("person", "confirmed", spelled),
            FaceChange::Unname => ("model", "found", Some("face".to_owned())),
            FaceChange::NotAFace => ("person", "removed", Some("face".to_owned())),
        };
        tx.execute(
            "UPDATE regions SET origin = ?1, state = ?2, label = ?3,
                    person_id = (SELECT id FROM people WHERE name = ?3 AND ?2 = 'confirmed')
              WHERE id = ?4",
            params![origin, state, label, shown.id],
        )
        .map_err(failed)?;
        relabel(tx, photo)?;
        touched.photo(photo);
        Ok(FaceStep {
            photo,
            face: Spot::of(&shown, Kind::Face),
            before,
            people,
        })
    })?;
    album.undo().push(Step::Face(step));
    Ok(album.next_revision())
}

pub fn restore(album: &Album, step: &FaceStep) -> AppResult<Vec<i64>> {
    let step = step.clone();
    album.write_photos(move |tx, touched| {
        if key(tx, step.photo)?.is_none() {
            return Ok(Vec::new());
        }
        if let Some(people) = &step.people {
            typed::put_people(tx, step.photo, people)?;
        }
        // Nothing to put back when the file changed since and the face went.
        let face = step.face.find(tx, step.photo)?;
        tx.execute(
            "UPDATE regions SET origin = ?1, state = ?2, label = ?3,
                    person_id = (SELECT id FROM people WHERE name = ?3 AND ?2 = 'confirmed')
              WHERE id = ?4 AND photo_id = ?5 AND kind = 'face'",
            params![
                step.before.origin,
                step.before.state,
                step.before.label,
                face,
                step.photo
            ],
        )
        .map_err(failed)?;
        relabel(tx, step.photo)?;
        touched.photo(step.photo);
        Ok(vec![step.photo])
    })
}
