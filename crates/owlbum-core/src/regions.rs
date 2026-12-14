//! Boxes on photos (docs/07-tagging.md, "Boxes"; issue 330): where a model
//! found something, in the album's `regions` table.
//!
//! A box is kept as fractions of the **upright picture before any edit**,
//! from its top left corner: the picture the models see and the one
//! `photos.width` and `photos.height` describe. An edit moves boxes only
//! when they are drawn or when the edit is saved into the file
//! ([`follow_edit`]).

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::album::{schema, sqlite_error};
use crate::edit::{EditPlan, IDENTITY, PhotoEdit, edit_plan};
use crate::error::AppResult;
use crate::tagging::results::ObjectCount;
use crate::text;

pub mod corrections;
pub mod faces;
pub mod gallery;
pub mod likeness;
pub mod naming;

/// A box as fractions (0 to 1) of a picture, from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    /// The part of the box between two opposite corners that lies inside
    /// the picture; None when nothing of it does, or a number is not finite.
    pub fn between(a: (f64, f64), b: (f64, f64)) -> Option<Self> {
        if ![a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) {
            return None;
        }
        let x = a.0.min(b.0).clamp(0.0, 1.0);
        let y = a.1.min(b.1).clamp(0.0, 1.0);
        let w = a.0.max(b.0).clamp(0.0, 1.0) - x;
        let h = a.1.max(b.1).clamp(0.0, 1.0) - y;
        (w > 0.0 && h > 0.0).then_some(Self { x, y, w, h })
    }

    /// Whether the two detections cover mostly the same area.
    fn matches(self, other: Self) -> bool {
        let width = (self.x + self.w).min(other.x + other.w) - self.x.max(other.x);
        let height = (self.y + self.h).min(other.y + other.h) - self.y.max(other.y);
        let shared = width.max(0.0) * height.max(0.0);
        shared > 0.0 && 3.0 * shared >= self.w * self.h + other.w * other.h
    }

    /// Whether two boxes are around one face. Programs draw a face's box
    /// with more or less of the head, so each holding the other's middle is
    /// enough.
    fn same_face(self, other: Self) -> bool {
        let holds = |a: Self, b: Self| {
            let (x, y) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
            (a.x..=a.x + a.w).contains(&x) && (a.y..=a.y + a.h).contains(&y)
        };
        self.matches(other) || (holds(self, other) && holds(other, self))
    }
}

/// One thing a model found in a photo, or the part of the photo that gave
/// a label.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Lower case.
    pub label: String,
    /// None when the model gives no score.
    pub score: Option<f32>,
    pub at: Rect,
    pub kind: Kind,
    /// What the model made of a face, to find the same person elsewhere
    /// ([`likeness`]). None for anything else, and when read back.
    pub likeness: Option<Vec<f32>>,
}

/// What a box is around.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The thing the label names.
    Object,
    /// A face. Its label is "face" until a person names it.
    Face,
    /// The part of the photo Look closer gave the label from, not where
    /// the thing is.
    Part,
}

impl Kind {
    /// The name in the table.
    fn as_str(self) -> &'static str {
        match self {
            Kind::Object => "object",
            Kind::Face => "face",
            Kind::Part => "part",
        }
    }

    fn of(name: &str) -> Self {
        match name {
            "face" => Kind::Face,
            "part" => Kind::Part,
            _ => Kind::Object,
        }
    }
}

fn failed(e: rusqlite::Error) -> crate::AppError {
    sqlite_error(text::album::WRITING_DATABASE)(e)
}

/// Replaces the boxes one tagger and model gave a photo.
pub fn replace_found(
    tx: &Transaction<'_>,
    photo: i64,
    (tagger, model): (&str, &str),
    found: &[Found],
) -> AppResult<()> {
    // A correction keeps the original label and footprint as a hidden
    // person-origin row. Match the original location even if the visible
    // box was moved or renamed. A box a person confirmed or drew stands for
    // the same find by any model.
    let suppressed: Vec<(Kind, Option<String>, Rect, i64)> = tx
        .prepare_cached(
            "SELECT kind, label, x, y, w, h, id FROM regions
             WHERE photo_id = ?1 AND kind IN ('object', 'face') AND origin = 'person'
               AND (state = 'confirmed' OR kind = 'face'
                    OR (state = 'removed' AND tagger = ?2 AND model_id = ?3))",
        )
        .map_err(failed)?
        .query_map(params![photo, tagger, model], |r| {
            Ok((
                Kind::of(&r.get::<_, String>(0)?),
                r.get(1)?,
                Rect {
                    x: r.get(2)?,
                    y: r.get(3)?,
                    w: r.get(4)?,
                    h: r.get(5)?,
                },
                r.get(6)?,
            ))
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    let refused = likeness::refused(tx, photo)?;
    // Faces are the photo's, whichever model found them: the newest run's.
    tx.execute(
        "DELETE FROM regions WHERE photo_id = ?1 AND origin = 'model' AND tagger = ?2
           AND (model_id = ?3 OR kind = 'face')",
        params![photo, tagger, model],
    )
    .map_err(failed)?;
    let mut st = tx
        .prepare_cached(
            "INSERT INTO regions (photo_id, kind, origin, tagger, model_id, label, score, x, y, w, h)
             VALUES (?1, ?10, 'model', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .map_err(failed)?;
    for f in found {
        let known = |(kind, label, at, _): &&(Kind, Option<String>, Rect, i64)| {
            *kind == f.kind
                && match kind {
                    Kind::Face => at.same_face(f.at),
                    _ => label.as_deref() == Some(&f.label) && at.matches(f.at),
                }
        };
        if let Some((_, _, _, id)) = suppressed.iter().find(known) {
            // The box stays the person's; what the face looks like is new.
            likeness::keep(tx, *id, model, f.likeness.as_deref())?;
            continue;
        }
        let Rect { x, y, w, h } = f.at;
        st.execute(params![
            photo,
            tagger,
            model,
            f.label,
            f.score,
            x,
            y,
            w,
            h,
            f.kind.as_str()
        ])
        .map_err(failed)?;
        if f.kind == Kind::Face {
            let id = tx.last_insert_rowid();
            likeness::keep(tx, id, model, f.likeness.as_deref())?;
            for (_, name) in refused.iter().filter(|(at, _)| at.same_face(f.at)) {
                likeness::refuse(tx, id, name)?;
            }
        }
    }
    Ok(())
}

/// The boxes one tagger and model gave a photo, in the order found. None in
/// an album from before version 9, read view-only.
pub fn found(
    conn: &Connection,
    photo: i64,
    (tagger, model): (&str, &str),
) -> AppResult<Vec<Found>> {
    Ok(found_with_ids(conn, photo, (tagger, model))?
        .into_iter()
        .map(|(_, region)| region)
        .collect())
}

pub(crate) fn found_with_ids(
    conn: &Connection,
    photo: i64,
    (tagger, model): (&str, &str),
) -> AppResult<Vec<(i64, Found)>> {
    if schema::version(conn)? < 9 {
        return Ok(Vec::new());
    }
    let mut st = conn
        .prepare_cached(
            "SELECT label, score, x, y, w, h, id, kind FROM regions
              WHERE photo_id = ?1 AND origin = 'model' AND tagger = ?2 AND model_id = ?3
                AND state != 'removed'
              ORDER BY id",
        )
        .map_err(failed)?;
    let rows = st
        .query_map(params![photo, tagger, model], |r| {
            Ok((
                r.get(6)?,
                Found {
                    label: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    score: r.get(1)?,
                    at: Rect {
                        x: r.get(2)?,
                        y: r.get(3)?,
                        w: r.get(4)?,
                        h: r.get(5)?,
                    },
                    kind: Kind::of(&r.get::<_, String>(7)?),
                    likeness: None,
                },
            ))
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    Ok(rows)
}

/// The objects of a tagger's result after what a person said about its
/// boxes (issue 354): where a box of a label was confirmed or rejected, the
/// boxes left are counted instead of the model's number, and a label with
/// none left goes.
pub fn counted(
    conn: &Connection,
    photo: i64,
    (tagger, model): (&str, &str),
    stored: &[ObjectCount],
) -> AppResult<Vec<ObjectCount>> {
    if schema::version(conn)? < 9 {
        return Ok(stored.to_vec());
    }
    // A face that was named still counts as a face.
    let judged: BTreeMap<String, u32> = conn
        .prepare_cached(
            "SELECT iif(kind = 'face', 'face', label) AS what, sum(state != 'removed')
               FROM regions
              WHERE photo_id = ?1 AND kind IN ('object', 'face') AND tagger = ?2
                AND (model_id = ?3 OR state = 'confirmed')
              GROUP BY what HAVING max(origin = 'person')",
        )
        .map_err(failed)?
        .query_map(params![photo, tagger, model], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    let mut out: Vec<ObjectCount> = stored.to_vec();
    for o in &mut out {
        if let Some(n) = judged.get(&o.label.to_lowercase()) {
            o.count = *n;
        }
    }
    out.retain(|o| o.count > 0);
    for (label, count) in judged {
        if count > 0 && !out.iter().any(|o| o.label.to_lowercase() == label) {
            out.push(ObjectCount { label, count });
        }
    }
    Ok(out)
}

/// The objects a person drew or renamed, counted by label.
pub fn drawn(conn: &Connection, photo: i64) -> AppResult<Vec<ObjectCount>> {
    conn.prepare_cached(
        "SELECT label, count(*) FROM regions
          WHERE photo_id = ?1 AND kind = 'object' AND origin = 'person'
            AND state = 'confirmed' AND tagger IS NULL GROUP BY label",
    )
    .map_err(failed)?
    .query_map([photo], |r| {
        Ok(ObjectCount {
            label: r.get(0)?,
            count: r.get(1)?,
        })
    })
    .map_err(failed)?
    .collect::<Result<_, _>>()
    .map_err(failed)
}

/// Where a box was when a person changed it, so that Undo finds it again.
#[derive(Debug, Clone, PartialEq)]
struct Spot {
    id: i64,
    kind: Kind,
    /// The label of an object; a face is known by its place alone.
    label: Option<String>,
    at: Rect,
}

impl Spot {
    fn of(shown: &crate::tagging::tags::ObjectRegion, kind: Kind) -> Self {
        Self {
            id: shown.id,
            kind,
            label: (kind == Kind::Object).then(|| shown.label.clone()),
            at: Rect {
                x: shown.x,
                y: shown.y,
                w: shown.w,
                h: shown.h,
            },
        }
    }

    /// The row of the box now. A tagger that ran again replaced its own
    /// rows, and SQLite may give an old id to another box, so the place
    /// decides; the id alone counts only for a row that is a person's,
    /// which no run replaces (saving an edit moves it).
    fn find(&self, tx: &Transaction<'_>, photo: i64) -> AppResult<Option<i64>> {
        tx.query_row(
            "SELECT id FROM (
               SELECT id, origin, abs(x - ?5) < 0.000001 AND abs(y - ?6) < 0.000001
                  AND abs(w - ?7) < 0.000001 AND abs(h - ?8) < 0.000001 AS here
                 FROM regions
                WHERE photo_id = ?1 AND kind = ?2 AND origin != 'file'
                  AND (?3 IS NULL OR label = ?3))
              WHERE here OR (id = ?4 AND origin = 'person')
              ORDER BY here DESC, id = ?4 DESC LIMIT 1",
            params![
                photo,
                self.kind.as_str(),
                self.label,
                self.id,
                self.at.x,
                self.at.y,
                self.at.w,
                self.at.h
            ],
            |r| r.get(0),
        )
        .optional()
        .map_err(failed)
    }
}

/// Drops boxes for a replacement image before its dimensions are written.
pub fn drop_found(tx: &Transaction<'_>, photo: i64, width: u32, height: u32) -> AppResult<()> {
    tx.execute(
        "DELETE FROM regions WHERE photo_id = ?1 AND (
            origin = 'model' OR state = 'removed' OR NOT EXISTS (
                SELECT 1 FROM photos WHERE id = ?1 AND width > 0 AND height > 0
                  AND ?2 > 0 AND ?3 > 0 AND width * ?3 = height * ?2
            )
        )",
        params![photo, width, height],
    )
    .map_err(failed)?;
    Ok(())
}

/// A point of the upright picture, as fractions, in the edited picture's
/// fractions: flip, turn about the centre, frame, crop, as the edit is drawn.
fn through_point(plan: &EditPlan, (x, y): (f64, f64)) -> (f64, f64) {
    let (w, h) = (f64::from(plan.pic.w), f64::from(plan.pic.h));
    let x = if plan.flip { 1.0 - x } else { x };
    let (dx, dy) = ((x - 0.5) * w, (y - 0.5) * h);
    let (sin, cos) = plan.angle.to_radians().sin_cos();
    let px = dx * cos - dy * sin + f64::from(plan.frame.w) / 2.0 - f64::from(plan.crop.left);
    let py = dx * sin + dy * cos + f64::from(plan.frame.h) / 2.0 - f64::from(plan.crop.top);
    (px / f64::from(plan.out.w), py / f64::from(plan.out.h))
}

/// The upright box that holds `r` after the edit, cut to the edited picture;
/// None when the crop left its centre out.
pub fn through_edit(plan: &EditPlan, r: Rect) -> Option<Rect> {
    let (cx, cy) = through_point(plan, (r.x + r.w / 2.0, r.y + r.h / 2.0));
    if !(0.0..=1.0).contains(&cx) || !(0.0..=1.0).contains(&cy) {
        return None;
    }
    let corners = [
        (r.x, r.y),
        (r.x + r.w, r.y),
        (r.x, r.y + r.h),
        (r.x + r.w, r.y + r.h),
    ]
    .map(|p| through_point(plan, p));
    let min = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::INFINITY, f64::min);
    let max = |f: fn(&(f64, f64)) -> f64| corners.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
    Rect::between((min(|p| p.0), min(|p| p.1)), (max(|p| p.0), max(|p| p.1)))
}

/// Moves a photo's boxes to where `saved` put them, in the transaction that
/// records the saved file: from now on that file is the unedited picture. A
/// box whose centre was cropped away goes. `size` is the picture's size
/// before the save. When it is not known, or `saved` is not (recovery
/// passes the identity then), no box can be placed and all go.
pub fn follow_edit(
    tx: &Transaction<'_>,
    photo: i64,
    saved: &PhotoEdit,
    size: Option<(u32, u32)>,
) -> AppResult<()> {
    let plan = match size {
        Some((w, h)) if w > 0 && h > 0 && *saved != IDENTITY => edit_plan(w, h, saved, false),
        _ => {
            tx.execute("DELETE FROM regions WHERE photo_id = ?1", [photo])
                .map_err(failed)?;
            return Ok(());
        }
    };
    let boxes: Vec<(i64, Rect, Option<String>)> = tx
        .prepare_cached("SELECT id, x, y, w, h, points FROM regions WHERE photo_id = ?1")
        .map_err(failed)?
        .query_map([photo], |r| {
            let at = Rect {
                x: r.get(1)?,
                y: r.get(2)?,
                w: r.get(3)?,
                h: r.get(4)?,
            };
            Ok((r.get(0)?, at, r.get(5)?))
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    for (id, at, points) in boxes {
        let Some(at) = through_edit(&plan, at) else {
            tx.execute("DELETE FROM regions WHERE id = ?1", [id])
                .map_err(failed)?;
            continue;
        };
        let points = points
            .and_then(|p| serde_json::from_str::<Vec<(f64, f64)>>(&p).ok())
            .map(|p| {
                let moved: Vec<_> = p.into_iter().map(|p| through_point(&plan, p)).collect();
                serde_json::to_string(&moved).unwrap_or_default()
            });
        tx.execute(
            "UPDATE regions SET x = ?2, y = ?3, w = ?4, h = ?5, points = ?6 WHERE id = ?1",
            params![id, at.x, at.y, at.w, at.h, points],
        )
        .map_err(failed)?;
    }
    Ok(())
}

/// The upright size in a photo's row; None when it is not known.
pub fn picture_size(tx: &Transaction<'_>, photo: i64) -> AppResult<Option<(u32, u32)>> {
    let size: Option<(Option<u32>, Option<u32>)> = tx
        .query_row(
            "SELECT width, height FROM photos WHERE id = ?1",
            [photo],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(failed)?;
    Ok(size.and_then(|(w, h)| w.zip(h)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::CropRect;
    use crate::edit::render::render_rgba;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn close(a: Rect, b: Rect) -> bool {
        [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
            .iter()
            .all(|(a, b)| (a - b).abs() < 1e-9)
    }

    #[test]
    fn a_box_is_cut_to_the_picture() {
        assert_eq!(
            Rect::between((0.5, 0.75), (-1.0, 2.0)),
            Some(rect(0.0, 0.75, 0.5, 0.25))
        );
        assert_eq!(Rect::between((0.2, 0.2), (0.2, 0.9)), None);
        assert_eq!(Rect::between((1.1, 0.1), (1.4, 0.2)), None);
        assert_eq!(Rect::between((f64::NAN, 0.1), (1.4, 0.2)), None);
    }

    #[test]
    fn flip_turn_and_crop_by_hand() {
        let r = rect(0.1, 0.2, 0.3, 0.4);
        let through = |e: PhotoEdit| through_edit(&edit_plan(400, 200, &e, false), r);
        let flip = PhotoEdit {
            flip: true,
            ..IDENTITY
        };
        assert!(close(through(flip).unwrap(), rect(0.6, 0.2, 0.3, 0.4)));
        // A quarter turn clockwise: the left edge becomes the top.
        let turn = PhotoEdit {
            rotate: 90,
            ..IDENTITY
        };
        assert!(close(through(turn).unwrap(), rect(0.4, 0.1, 0.4, 0.3)));
        // The crop keeps the left half: the box is cut by nothing, doubled.
        let crop = |x: f64, w: f64| PhotoEdit {
            crop: CropRect {
                x,
                y: 0.0,
                w,
                h: 1.0,
            },
            ..IDENTITY
        };
        assert!(close(
            through(crop(0.0, 0.5)).unwrap(),
            rect(0.2, 0.2, 0.6, 0.4)
        ));
        // The centre (0.25) is inside from 0.2 on, and outside from 0.3 on.
        assert!(close(
            through(crop(0.2, 0.8)).unwrap(),
            rect(0.0, 0.2, 0.25, 0.4)
        ));
        assert_eq!(through(crop(0.3, 0.7)), None);
    }

    /// The box lands where the program's own renderer puts the pixels.
    #[test]
    fn boxes_land_on_the_rendered_pixels() {
        let (w, h) = (240u32, 160u32);
        let r = rect(0.4, 0.3, 0.2, 0.25);
        let inside = |x: u32, y: u32| {
            let (fx, fy) = (f64::from(x) / 240.0, f64::from(y) / 160.0);
            fx >= r.x && fx < r.x + r.w && fy >= r.y && fy < r.y + r.h
        };
        let src: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let v = if inside(x, y) { 255 } else { 0 };
                [v, v, v, 255]
            })
            .collect();
        for rotate in [0u16, 90, 180, 270] {
            for flip in [false, true] {
                for straighten in [0.0, 7.0, -12.5] {
                    let e = PhotoEdit {
                        rotate,
                        flip,
                        straighten,
                        crop: CropRect {
                            x: 0.1,
                            y: 0.05,
                            w: 0.8,
                            h: 0.9,
                        },
                        ..IDENTITY
                    };
                    let (plan, px) = render_rgba(w, h, &src, &e);
                    let got = through_edit(&plan, r).unwrap();
                    let (ow, oh) = (f64::from(plan.out.w), f64::from(plan.out.h));
                    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, 0f64, 0f64);
                    for (i, p) in px.as_chunks::<4>().0.iter().enumerate() {
                        if p[0] > 127 {
                            let i = u32::try_from(i).unwrap();
                            let (x, y) = (f64::from(i % plan.out.w), f64::from(i / plan.out.w));
                            x0 = x0.min(x);
                            y0 = y0.min(y);
                            x1 = x1.max(x + 1.0);
                            y1 = y1.max(y + 1.0);
                        }
                    }
                    for (a, b) in [
                        (got.x * ow, x0),
                        (got.y * oh, y0),
                        ((got.x + got.w) * ow, x1),
                        ((got.y + got.h) * oh, y1),
                    ] {
                        assert!((a - b).abs() <= 1.5, "{e:?}: {a} against {b}");
                    }
                }
            }
        }
    }
}
