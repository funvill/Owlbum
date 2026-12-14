//! Object box changes and their album Undo step.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{Kind, Rect, Spot, failed};
use crate::album::{Album, undo::Step};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::tagging::{store::relabel, tags::ObjectRegion};

pub(crate) fn visible(conn: &Connection, photo: i64) -> AppResult<Option<Vec<ObjectRegion>>> {
    if crate::album::schema::version(conn)? < 9 {
        return Ok(None);
    }
    let boxes: Vec<_> = conn
        .prepare_cached(
            "SELECT id, label, x, y, w, h, tagger, score FROM regions WHERE photo_id = ?1
         AND kind = 'object' AND origin = 'person' AND state = 'confirmed' ORDER BY id",
        )
        .map_err(failed)?
        .query_map([photo], |r| {
            Ok(ObjectRegion {
                id: r.get(0)?,
                label: r.get(1)?,
                score: r.get(7)?,
                x: r.get(2)?,
                y: r.get(3)?,
                w: r.get(4)?,
                h: r.get(5)?,
                part: false,
                checked: true,
                source: r.get(6)?,
            })
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    Ok((!boxes.is_empty()).then_some(boxes))
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BoxChange {
    Draw {
        label: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Update {
        label: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Remove,
    /// The box a tagger found is right: it is kept when the photo is tagged
    /// again, by any model.
    Confirm,
    /// Takes [`BoxChange::Confirm`] back.
    Unconfirm,
}

#[derive(Debug, Clone, PartialEq)]
struct Before {
    spot: Spot,
    origin: String,
    state: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BoxStep {
    pub photo: i64,
    file_key: String,
    before: Option<Before>,
    added: Option<i64>,
}

pub(super) fn gone() -> AppError {
    AppError::new(
        ErrorCode::PhotoNotFound,
        "That photo or object box is no longer available.",
    )
}

fn read(tx: &Transaction<'_>, photo: i64, expected: &ObjectRegion) -> AppResult<Before> {
    tx.query_row(
        "SELECT origin, state FROM regions WHERE photo_id = ?1 AND id = ?2
         AND kind = 'object' AND state != 'removed' AND label = ?3
         AND abs(x - ?4) < 0.000001 AND abs(y - ?5) < 0.000001
         AND abs(w - ?6) < 0.000001 AND abs(h - ?7) < 0.000001",
        params![
            photo,
            expected.id,
            expected.label,
            expected.x,
            expected.y,
            expected.w,
            expected.h
        ],
        |r| {
            Ok(Before {
                spot: Spot::of(expected, Kind::Object),
                origin: r.get(0)?,
                state: r.get(1)?,
            })
        },
    )
    .optional()
    .map_err(failed)?
    .ok_or_else(gone)
}

fn insert(tx: &Transaction<'_>, photo: i64, label: &str, at: Rect) -> AppResult<i64> {
    tx.query_row(
        "INSERT INTO regions (photo_id, kind, origin, label, x, y, w, h, state)
         VALUES (?1, 'object', 'person', ?2, ?3, ?4, ?5, ?6, 'confirmed') RETURNING id",
        params![photo, label, at.x, at.y, at.w, at.h],
        |r| r.get(0),
    )
    .map_err(failed)
}

pub(super) fn key(tx: &Transaction<'_>, photo: i64) -> AppResult<Option<String>> {
    tx.query_row(
        "SELECT file_key FROM photos WHERE id = ?1 AND missing = 0",
        [photo],
        |r| r.get(0),
    )
    .optional()
    .map_err(failed)
}

pub fn change(
    album: &Album,
    photo: i64,
    region: Option<ObjectRegion>,
    action: BoxChange,
) -> AppResult<u64> {
    if let Some(message) = album.db().view_only_message() {
        return Err(AppError::new(ErrorCode::ViewOnly, message));
    }
    if matches!(action, BoxChange::Draw { .. }) != region.is_none() {
        return Err(gone());
    }
    if !album
        .index()
        .read(|v| u32::try_from(photo).is_ok_and(|id| v.get(id).is_some()))
    {
        return Err(gone());
    }
    let replacement = match action.clone() {
        BoxChange::Draw { label, x, y, w, h } | BoxChange::Update { label, x, y, w, h } => {
            let label = label.trim().to_lowercase();
            let Some(at) = Rect::between((x, y), (x + w, y + h)).filter(|_| {
                w > 0.0 && h > 0.0 && !label.is_empty() && label.chars().count() <= 100
            }) else {
                return Err(AppError::internal(
                    "Enter an object name and draw a box inside the photo.",
                ));
            };
            Some((label, at))
        }
        BoxChange::Remove | BoxChange::Confirm | BoxChange::Unconfirm => None,
    };
    // What the box in the table becomes. A box a person drew has no tagger
    // to go back to, so it stays as it is.
    let becomes = match action {
        BoxChange::Confirm => "origin = 'person', state = 'confirmed'",
        BoxChange::Unconfirm => {
            "origin = iif(tagger IS NULL, origin, 'model'),
             state = iif(tagger IS NULL, state, 'found')"
        }
        _ => "origin = 'person', state = 'removed'",
    };
    let step = album.write_photos(move |tx, touched| {
        let file_key = key(tx, photo)?.ok_or_else(gone)?;
        let before = region
            .as_ref()
            .map(|expected| read(tx, photo, expected))
            .transpose()?;
        if let Some(before) = &before {
            tx.execute(
                &format!("UPDATE regions SET {becomes} WHERE id = ?1"),
                [before.spot.id],
            )
            .map_err(failed)?;
        }
        let added = replacement
            .map(|(label, at)| insert(tx, photo, &label, at))
            .transpose()?;
        relabel(tx, photo)?;
        touched.photo(photo);
        Ok(BoxStep {
            photo,
            file_key,
            before,
            added,
        })
    })?;
    album.undo().push(Step::ObjectBox(step));
    Ok(album.next_revision())
}

pub fn restore(album: &Album, step: &BoxStep) -> AppResult<Vec<i64>> {
    let step = step.clone();
    album.write_photos(move |tx, touched| {
        if key(tx, step.photo)?.as_deref() != Some(&step.file_key) {
            return Ok(Vec::new());
        }
        if let Some(id) = step.added {
            tx.execute(
                "DELETE FROM regions WHERE id = ?1 AND photo_id = ?2 AND origin = 'person'",
                params![id, step.photo],
            )
            .map_err(failed)?;
        }
        if let Some(before) = step.before
            && let Some(id) = before.spot.find(tx, step.photo)?
        {
            tx.execute(
                "UPDATE regions SET state = ?1, origin = ?2 WHERE id = ?3 AND photo_id = ?4",
                params![before.state, before.origin, id, step.photo],
            )
            .map_err(failed)?;
        }
        relabel(tx, step.photo)?;
        touched.photo(step.photo);
        Ok(vec![step.photo])
    })
}
