//! Named faces other programs left in a photo's XMP (issue 330): where they
//! are, as boxes of kind `face` and origin `file`.
//!
//! A packet measures a face on the picture **as stored**; a box is kept on
//! the upright one, so the EXIF orientation is applied here. A box whose
//! packet was measured on a picture of another shape is left out: the file
//! was cropped or turned since, and nothing says how.

use rusqlite::{Connection, Transaction, params};

use super::{Rect, failed, picture_size};
use crate::error::AppResult;
use crate::tagging::tags::ObjectRegion;
use crate::xmp::FaceArea;

/// How far two pictures' shapes may differ and be the same: a shrunk copy
/// is rounded to whole pixels.
const SAME_SHAPE: f64 = 0.01;

/// A point of the stored picture on the upright one, both as fractions, for
/// an EXIF orientation (1 to 8; anything else is upright already).
fn upright((x, y): (f64, f64), orientation: i64) -> (f64, f64) {
    match orientation {
        2 => (1.0 - x, y),
        3 => (1.0 - x, 1.0 - y),
        4 => (x, 1.0 - y),
        5 => (y, x),
        6 => (1.0 - y, x),
        7 => (1.0 - y, 1.0 - x),
        8 => (y, 1.0 - x),
        _ => (x, y),
    }
}

/// Where `face` is on the upright picture of `width` by `height`. None when
/// it was measured on a picture of another shape, or its middle is outside.
pub fn place(face: &FaceArea, orientation: i64, width: u32, height: u32) -> Option<Rect> {
    let (w, h) = (f64::from(width), f64::from(height));
    let stored = if (5..=8).contains(&orientation) {
        h / w
    } else {
        w / h
    };
    let measured = face.applied_to.0 / face.applied_to.1;
    let same = (measured / stored - 1.0).abs() <= SAME_SHAPE;
    let ((cx, cy), (fw, fh)) = (face.centre, face.size);
    let inside = (0.0..=1.0).contains(&cx) && (0.0..=1.0).contains(&cy);
    if !same || !inside || fw <= 0.0 || fh <= 0.0 {
        return None;
    }
    Rect::between(
        upright((cx - fw / 2.0, cy - fh / 2.0), orientation),
        upright((cx + fw / 2.0, cy + fh / 2.0), orientation),
    )
}

/// Takes the faces a file holds into photo `photo`: all of them in place of
/// the ones read before with `replace`, else only when it has none. Faces
/// that cannot be placed change nothing. Answers whether a box changed.
pub fn take(
    tx: &Transaction<'_>,
    photo: i64,
    faces: &[FaceArea],
    orientation: i64,
    replace: bool,
) -> AppResult<bool> {
    let Some((width, height)) = picture_size(tx, photo)?.filter(|(w, h)| *w > 0 && *h > 0) else {
        return Ok(false);
    };
    let placed: Vec<(&str, Rect)> = faces
        .iter()
        .filter_map(|f| Some((f.name.as_str(), place(f, orientation, width, height)?)))
        .collect();
    if placed.is_empty() {
        return Ok(false);
    }
    let held: Vec<(String, Rect)> = tx
        .prepare_cached(
            "SELECT label, x, y, w, h FROM regions
              WHERE photo_id = ?1 AND kind = 'face' AND origin = 'file' ORDER BY id",
        )
        .map_err(failed)?
        .query_map([photo], |r| {
            let at = Rect {
                x: r.get(1)?,
                y: r.get(2)?,
                w: r.get(3)?,
                h: r.get(4)?,
            };
            Ok((r.get(0)?, at))
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    let same = held.len() == placed.len()
        && held
            .iter()
            .zip(&placed)
            .all(|(a, b)| a.0 == b.0 && a.1 == b.1);
    if same || (!replace && !held.is_empty()) {
        return Ok(false);
    }
    tx.execute(
        "DELETE FROM regions WHERE photo_id = ?1 AND kind = 'face' AND origin = 'file'",
        [photo],
    )
    .map_err(failed)?;
    let mut insert = tx
        .prepare_cached(
            "INSERT INTO regions (photo_id, kind, origin, label, x, y, w, h, person_id)
             VALUES (?1, 'face', 'file', ?2, ?3, ?4, ?5, ?6,
                     (SELECT id FROM people WHERE name = ?2))",
        )
        .map_err(failed)?;
    for (name, at) in placed {
        insert
            .execute(params![photo, name, at.x, at.y, at.w, at.h])
            .map_err(failed)?;
    }
    Ok(true)
}

/// The faces to show, named ones first: those the file names, those a
/// person named, and `found`, the ones of the results shown.
///
/// A name shows while its person is among the photo's People, under the
/// spelling the album has. Matched by name, since a person with no photos
/// left is deleted and Undo brings the name back under a new id. Once the
/// name is gone from People, the file's face is not shown, and a face a
/// person named is an unnamed one again. A face that is in more than one of
/// these is shown once: a person's name before the file's, and both before
/// a find.
pub(crate) fn visible(
    conn: &Connection,
    photo: i64,
    found: Vec<ObjectRegion>,
) -> AppResult<Option<Vec<ObjectRegion>>> {
    if crate::album::schema::version(conn)? < 9 {
        return Ok(None);
    }
    let known: Vec<_> = conn
        .prepare_cached(
            "SELECT r.id, p.name, r.x, r.y, r.w, r.h, r.origin = 'person', r.tagger, r.score
               FROM regions r
               LEFT JOIN people p ON p.name = r.label
                AND EXISTS (SELECT 1 FROM photo_people pp
                             WHERE pp.person_id = p.id AND pp.photo_id = r.photo_id)
              WHERE r.photo_id = ?1 AND r.kind = 'face' AND r.state != 'removed'
                AND (r.origin = 'person' OR (r.origin = 'file' AND p.name IS NOT NULL))
              ORDER BY r.origin = 'file', r.id",
        )
        .map_err(failed)?
        .query_map([photo], |r| {
            let name: Option<String> = r.get(1)?;
            Ok(ObjectRegion {
                id: r.get(0)?,
                checked: name.is_some() && r.get(6)?,
                label: name.unwrap_or_default(),
                score: r.get(8)?,
                x: r.get(2)?,
                y: r.get(3)?,
                w: r.get(4)?,
                h: r.get(5)?,
                part: false,
                source: r.get(7)?,
            })
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    let at = |r: &ObjectRegion| Rect {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
    };
    let mut faces: Vec<ObjectRegion> = Vec::new();
    for face in known {
        // A name a person gave stands before the file's; a face they left
        // unnamed does not. Two faces of the file are its own business.
        let twice = face.source.is_none()
            && faces
                .iter()
                .any(|f| f.checked && at(f).same_face(at(&face)));
        if !twice {
            faces.retain(|f| f.source.is_none() || f.checked || !at(f).same_face(at(&face)));
            faces.push(face);
        }
    }
    let named = faces.len();
    for mut face in found {
        if !faces[..named].iter().any(|f| at(f).same_face(at(&face))) {
            face.label = String::new();
            faces.push(face);
        }
    }
    faces.sort_by_key(|f| f.label.is_empty());
    Ok((!faces.is_empty()).then_some(faces))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A face on the stored picture, marked in its pixels, is where the
    /// mark is once the picture is turned upright.
    #[test]
    fn a_face_lands_on_the_same_pixels_under_every_orientation() {
        use owlbum_fixtures::picture::store_for_orientation;
        let (w, h) = (80_u32, 60_u32);
        // Upright: the mark covers x 10 to 30 and y 40 to 50.
        let picture = image::RgbImage::from_fn(w, h, |x, y| {
            let on = (10..30).contains(&x) && (40..50).contains(&y);
            image::Rgb([if on { 255 } else { 0 }; 3])
        });
        for n in 1..=8_u8 {
            let stored = store_for_orientation(&picture, n);
            let on: Vec<(u32, u32)> = stored
                .enumerate_pixels()
                .filter(|(_, _, p)| p.0[0] == 255)
                .map(|(x, y, _)| (x, y))
                .collect();
            let x0 = f64::from(on.iter().map(|p| p.0).min().unwrap());
            let x1 = f64::from(on.iter().map(|p| p.0).max().unwrap() + 1);
            let y0 = f64::from(on.iter().map(|p| p.1).min().unwrap());
            let y1 = f64::from(on.iter().map(|p| p.1).max().unwrap() + 1);
            let (sw, sh) = (f64::from(stored.width()), f64::from(stored.height()));
            let face = FaceArea {
                name: "Ada".into(),
                centre: ((x0 + x1) / 2.0 / sw, (y0 + y1) / 2.0 / sh),
                size: ((x1 - x0) / sw, (y1 - y0) / sh),
                // Measured on a copy of half the size.
                applied_to: (sw / 2.0, sh / 2.0),
            };
            let at = place(&face, n.into(), w, h).unwrap();
            let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
            assert!(
                near(at.x, 10.0 / 80.0)
                    && near(at.y, 40.0 / 60.0)
                    && near(at.w, 20.0 / 80.0)
                    && near(at.h, 10.0 / 60.0),
                "orientation {n}: {at:?}"
            );
        }
    }

    #[test]
    fn a_face_measured_on_another_shape_or_outside_is_not_placed() {
        let face = FaceArea {
            name: "Ada".into(),
            centre: (0.5, 0.5),
            size: (0.2, 0.2),
            applied_to: (4000.0, 3000.0),
        };
        assert!(place(&face, 1, 400, 300).is_some());
        // Turned into the pixels since: the same numbers mean nothing now.
        assert_eq!(place(&face, 1, 300, 400), None);
        assert_eq!(place(&face, 6, 400, 300), None);
        // Cropped since.
        assert_eq!(place(&face, 1, 300, 300), None);
        let outside = FaceArea {
            centre: (1.2, 0.5),
            ..face.clone()
        };
        assert_eq!(place(&outside, 1, 400, 300), None);
        let flat = FaceArea {
            size: (0.2, 0.0),
            ..face.clone()
        };
        assert_eq!(place(&flat, 1, 400, 300), None);
        // One that sticks out is cut to the picture.
        let edge = FaceArea {
            centre: (0.05, 0.5),
            ..face
        };
        let at = place(&edge, 1, 400, 300).unwrap();
        assert!(at.x == 0.0 && (at.w - 0.15).abs() < 1e-9);
    }
}
