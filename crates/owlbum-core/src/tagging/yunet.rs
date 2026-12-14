//! YuNet, the face detector (docs/07-tagging.md, "Faces"; issue 338): its
//! input, its outputs turned into boxes, and the overlapping parts of a
//! picture it looks at so that small faces are found.
//!
//! The model takes one square of [`SIDE`] pixels, blue first, 0 to 255. For
//! each of three strides it gives one box per cell: how sure it is, twice,
//! and where the box is relative to the cell.

use image::{RgbImage, imageops};

use super::results::{Described, ObjectCount, Scoring};
use super::sface::Marks;
use crate::regions::{Found, Kind, Rect};

/// What a photo with faces is found by: `object:face`.
pub const LABEL: &str = "face";
/// The smallest score of a face that is kept.
pub const THRESHOLD: f32 = 0.7;
pub const MAX_FACES: usize = 100;

/// The model's input is a square of this many pixels.
pub const SIDE: u32 = 640;
/// The longest side of the whole picture in the look for large faces.
const CLOSE: u32 = 256;
pub const STRIDES: [u32; 3] = [8, 16, 32];
/// How far two neighbouring parts overlap: a face up to this size is whole
/// in one of them, and a larger one is found in the whole picture.
const OVERLAP: u32 = 160;
/// Two boxes that share more than this of their joint area are one face.
const SAME: f32 = 0.3;
/// As is a box with more than this of itself inside a surer one: half a
/// face, cut by a part's edge.
const INSIDE: f32 = 0.7;

/// A square of the picture for one run, and how to turn its boxes back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// The part of the picture, in its pixels.
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// Model pixels for one picture pixel, at most 1.
    scale: f32,
}

/// Where a part starts along a side, so that parts of [`SIDE`] cover it.
fn starts(length: u32) -> Vec<u32> {
    if length <= SIDE {
        return vec![0];
    }
    let step = SIDE - OVERLAP;
    let steps = (length - SIDE).div_ceil(step);
    (0..=steps)
        .map(|i| (u64::from(length - SIDE) * u64::from(i) / u64::from(steps)) as u32)
        .collect()
}

/// The squares to look at: the whole picture; when it is larger than the
/// model's input, its parts at full size; and the whole picture small, as
/// the model misses a face that fills its input, such as in a portrait.
pub fn looks(width: u32, height: u32) -> Vec<Look> {
    let whole = |side: u32| Look {
        x: 0,
        y: 0,
        w: width,
        h: height,
        scale: (side as f32 / width.max(height) as f32).min(1.0),
    };
    let mut out = vec![whole(SIDE)];
    if width.max(height) > SIDE {
        for y in starts(height) {
            for x in starts(width) {
                out.push(Look {
                    x,
                    y,
                    w: width.min(SIDE),
                    h: height.min(SIDE),
                    scale: 1.0,
                });
            }
        }
    }
    if width.max(height) > CLOSE {
        out.push(whole(CLOSE));
    }
    out
}

/// The model's input for one look: the part at the top left, the rest black.
pub fn tensor(rgb: &RgbImage, look: &Look) -> ([usize; 4], Vec<f32>) {
    let part = imageops::crop_imm(rgb, look.x, look.y, look.w, look.h);
    let part = if look.scale < 1.0 {
        let side = |n: u32| ((n as f32 * look.scale).round() as u32).clamp(1, SIDE);
        imageops::resize(
            &*part,
            side(look.w),
            side(look.h),
            imageops::FilterType::Triangle,
        )
    } else {
        part.to_image()
    };
    let side = SIDE as usize;
    let plane = side * side;
    let mut data = vec![0.0; 3 * plane];
    for (x, y, p) in part.enumerate_pixels() {
        let at = y as usize * side + x as usize;
        for c in 0..3 {
            data[c * plane + at] = f32::from(p[2 - c]);
        }
    }
    ([1, 3, side, side], data)
}

/// A face in the picture's pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    pub score: f32,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// Its eyes, nose and mouth corners.
    pub marks: Marks,
}

/// One stride's outputs: the two scores of each cell, and its box.
pub struct Cells<'a> {
    pub stride: u32,
    pub class: &'a [f32],
    pub object: &'a [f32],
    pub boxes: &'a [f32],
    pub marks: &'a [f32],
}

/// The faces of one stride of a look scoring at least `threshold`.
///
/// # Errors
///
/// When the outputs do not have the length the model must give.
pub fn decode(
    cells: &Cells<'_>,
    look: &Look,
    (width, height): (u32, u32),
    threshold: f32,
) -> Result<Vec<Face>, String> {
    let across = (SIDE / cells.stride) as usize;
    let count = across * across;
    if cells.class.len() != count
        || cells.object.len() != count
        || cells.boxes.len() != count * 4
        || cells.marks.len() != count * 10
    {
        return Err("the face detector returned damaged scores or boxes".into());
    }
    let stride = cells.stride as f32;
    let mut out = Vec::new();
    for i in 0..count {
        let score = (cells.class[i].clamp(0.0, 1.0) * cells.object[i].clamp(0.0, 1.0)).sqrt();
        let b = &cells.boxes[i * 4..][..4];
        if !score.is_finite() || score < threshold || !b.iter().all(|v| v.is_finite()) {
            continue;
        }
        let cx = ((i % across) as f32 + b[0]) * stride;
        let cy = ((i / across) as f32 + b[1]) * stride;
        let (w, h) = (b[2].exp() * stride, b[3].exp() * stride);
        let x = |v: f32| v / look.scale + look.x as f32;
        let y = |v: f32| v / look.scale + look.y as f32;
        let face = Face {
            score,
            left: x(cx - w / 2.0),
            top: y(cy - h / 2.0),
            right: x(cx + w / 2.0),
            bottom: y(cy + h / 2.0),
            marks: std::array::from_fn(|n| {
                let m = &cells.marks[i * 10 + n * 2..][..2];
                (
                    x(((i % across) as f32 + m[0]) * stride),
                    y(((i / across) as f32 + m[1]) * stride),
                )
            }),
        };
        // A face a part's edge cuts is whole in the next part, or in the
        // whole picture.
        let cut = (look.x > 0 && face.left <= look.x as f32)
            || (look.y > 0 && face.top <= look.y as f32)
            || (look.x + look.w < width && face.right >= (look.x + look.w) as f32)
            || (look.y + look.h < height && face.bottom >= (look.y + look.h) as f32);
        if !cut {
            out.push(face);
        }
    }
    Ok(out)
}

/// Each face once, the surest first.
pub fn once(mut faces: Vec<Face>) -> Vec<Face> {
    faces.sort_by(|a, b| b.score.total_cmp(&a.score));
    let area = |f: &Face| (f.right - f.left) * (f.bottom - f.top);
    let mut kept: Vec<Face> = Vec::new();
    for f in faces {
        let seen = kept.iter().any(|k| {
            let w = f.right.min(k.right) - f.left.max(k.left);
            let h = f.bottom.min(k.bottom) - f.top.max(k.top);
            let shared = w.max(0.0) * h.max(0.0);
            shared > SAME * (area(&f) + area(k) - shared) || shared > INSIDE * area(&f)
        });
        if !seen {
            kept.push(f);
        }
    }
    kept
}

/// The faces of every look as a tagger's result, with what `likeness` makes
/// of each.
pub fn result(
    faces: Vec<Face>,
    (width, height): (u32, u32),
    scoring: &Scoring,
    mut likeness: impl FnMut(&Face) -> Option<Vec<f32>>,
) -> Described {
    let (w, h) = (f64::from(width), f64::from(height));
    let found: Vec<Found> = once(faces)
        .into_iter()
        .filter_map(|f| {
            let at = Rect::between(
                (f64::from(f.left) / w, f64::from(f.top) / h),
                (f64::from(f.right) / w, f64::from(f.bottom) / h),
            )?;
            Some((f, at))
        })
        .take(scoring.max)
        .map(|(f, at)| Found {
            label: LABEL.to_owned(),
            score: Some(f.score),
            at,
            kind: Kind::Face,
            likeness: likeness(&f),
        })
        .collect();
    Described {
        description: None,
        objects: match u32::try_from(found.len()) {
            Ok(count) if count > 0 => vec![ObjectCount {
                label: LABEL.to_owned(),
                count,
            }],
            _ => Vec::new(),
        },
        found,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Scoring = Scoring {
        threshold: THRESHOLD,
        floor: None,
        max: MAX_FACES,
        closer: false,
    };

    #[test]
    fn a_picture_is_looked_at_whole_in_overlapping_parts_and_small() {
        assert_eq!(looks(200, 100).len(), 1);
        assert_eq!(looks(640, 480).len(), 2);
        let l = looks(1600, 1067);
        assert_eq!((l[0].scale, l[7].scale), (0.4, 0.16));
        let parts: Vec<_> = l[1..7].iter().map(|p| (p.x, p.y, p.w, p.h)).collect();
        assert_eq!(
            parts,
            [
                (0, 0, 640, 640),
                (480, 0, 640, 640),
                (960, 0, 640, 640),
                (0, 427, 640, 640),
                (480, 427, 640, 640),
                (960, 427, 640, 640),
            ]
        );
        // Every pixel is in a part, and neighbours overlap enough.
        for length in 641..3000 {
            let s = starts(length);
            assert_eq!((s[0], s[s.len() - 1] + SIDE), (0, length));
            assert!(s.windows(2).all(|p| p[1] - p[0] <= SIDE - OVERLAP));
        }
        assert_eq!(looks(1600, 300)[1].h, 300);
    }

    #[test]
    fn the_input_is_blue_first_unscaled_and_padded_with_black() {
        let rgb = RgbImage::from_pixel(1280, 320, image::Rgb([10, 20, 30]));
        let (shape, data) = tensor(&rgb, &looks(1280, 320)[0]);
        assert_eq!(shape, [1, 3, 640, 640]);
        let plane = 640 * 640;
        assert_eq!(
            [data[0], data[plane], data[2 * plane]],
            [30.0, 20.0, 10.0],
            "blue, green, red"
        );
        // 160 rows of picture, then black.
        assert_eq!((data[159 * 640 + 639], data[160 * 640]), (30.0, 0.0));
    }

    /// One stride 32 output with a box in one cell.
    fn one(cell: usize, class: f32, object: f32, b: [f32; 4]) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
        let (mut c, mut o, mut v) = (vec![0.0; 400], vec![0.0; 400], vec![0.0; 1600]);
        c[cell] = class;
        o[cell] = object;
        v[cell * 4..][..4].copy_from_slice(&b);
        (c, o, v)
    }

    fn read(out: &(Vec<f32>, Vec<f32>, Vec<f32>), look: &Look, size: (u32, u32)) -> Vec<Face> {
        let cells = Cells {
            stride: 32,
            class: &out.0,
            object: &out.1,
            boxes: &out.2,
            marks: &[0.5; 4000],
        };
        decode(&cells, look, size, THRESHOLD).unwrap()
    }

    #[test]
    fn a_cell_becomes_a_box_in_the_pictures_pixels() {
        // Row 2, column 3: the middle is at (3.5, 2.5) cells, two cells wide.
        let out = one(2 * 20 + 3, 0.81, 1.0, [0.5, 0.5, 2f32.ln(), 2f32.ln()]);
        let look = looks(1280, 1280)[0];
        let f = read(&out, &look, (1280, 1280))[0];
        assert!((f.score - 0.9).abs() < 1e-6);
        let close = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(close(f.left, 160.0) && close(f.right, 288.0), "{f:?}");
        assert!(close(f.top, 96.0) && close(f.bottom, 224.0), "{f:?}");
        assert!(close(f.marks[4].0, 224.0) && close(f.marks[4].1, 160.0));
        // Too unsure, or not a number.
        for (c, b) in [(0.4, 0.5), (f32::NAN, 0.5), (0.9, f32::NAN)] {
            let out = one(43, c, 1.0, [b, 0.5, 0.0, 0.0]);
            assert!(read(&out, &look, (1280, 1280)).is_empty());
        }
        let short = Cells {
            stride: 32,
            class: &[],
            object: &[],
            boxes: &[],
            marks: &[],
        };
        assert!(decode(&short, &look, (1280, 1280), 0.7).is_err());
    }

    #[test]
    fn a_face_cut_by_a_parts_edge_is_left_to_the_next_part() {
        let out = one(2 * 20, 1.0, 1.0, [0.5, 0.5, 2f32.ln(), 2f32.ln()]);
        let parts = looks(1120, 640);
        // At the picture's own edge it stays, at a part's inner edge not.
        assert_eq!(read(&out, &parts[1], (1120, 640)).len(), 1);
        assert_eq!(parts[2].x, 480);
        assert!(read(&out, &parts[2], (1120, 640)).is_empty());
    }

    #[test]
    fn a_face_seen_twice_is_one_and_neighbours_stay_two() {
        let face = |score, left, right| Face {
            score,
            left,
            top: 0.0,
            right,
            bottom: 100.0,
            marks: [(0.0, 0.0); 5],
        };
        let faces = vec![
            face(0.8, 5.0, 105.0),
            face(0.9, 0.0, 100.0),
            // Half of the first, and someone beside them.
            face(0.75, 0.0, 25.0),
            face(0.85, 110.0, 210.0),
        ];
        let d = result(faces.clone(), (1000, 1000), &ALL, |_| None);
        assert_eq!(d.objects[0].count, 2);
        assert_eq!(d.found[0].score, Some(0.9));
        assert_eq!(d.found[1].at.x, 0.11);
        assert!(d.found.iter().all(|f| f.kind == Kind::Face));
        let one = Scoring { max: 1, ..ALL };
        assert_eq!(result(faces, (1000, 1000), &one, |_| None).found.len(), 1);
        assert!(
            result(Vec::new(), (1000, 1000), &ALL, |_| None)
                .objects
                .is_empty(),
            "no chip for a photo with no face"
        );
    }
}
