//! SFace, which turns a face into numbers that are close together for the
//! same person (docs/07-tagging.md, "Faces"; issue 356).
//!
//! The model takes a face of [`SIDE`] pixels, upright, its eyes, nose and
//! mouth corners where [`MARKS`] says, red first, 0 to 255.

use image::RgbImage;

/// The model's input is a square of this many pixels.
pub const SIDE: u32 = 112;
/// How many numbers it gives.
pub const DIM: usize = 128;

/// A face's five points in the picture's pixels: the eye on the left of the
/// picture, the other, the nose, and the mouth's corners in that order.
pub type Marks = [(f32, f32); 5];

/// Where the model expects them.
const MARKS: Marks = [
    (38.2946, 51.6963),
    (73.5318, 51.5014),
    (56.0252, 71.7366),
    (41.5493, 92.3655),
    (70.7299, 92.2041),
];

/// Turns, sizes and moves the model's square onto the picture, so that its
/// points are as close to `marks` as can be. `x = a·u - b·v + c`,
/// `y = b·u + a·v + d`. None when the points are one point or not numbers.
fn onto(marks: &Marks) -> Option<[f32; 4]> {
    let mean = |m: &Marks| {
        let (x, y) = m.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
        (x / 5.0, y / 5.0)
    };
    let ((ux, uy), (px, py)) = (mean(&MARKS), mean(marks));
    let (mut along, mut across, mut size) = (0.0, 0.0, 0.0);
    for (from, to) in MARKS.iter().zip(marks) {
        let (u, v) = (from.0 - ux, from.1 - uy);
        let (x, y) = (to.0 - px, to.1 - py);
        along += u * x + v * y;
        across += u * y - v * x;
        size += u * u + v * v;
    }
    let (a, b) = (along / size, across / size);
    let scale = a.hypot(b);
    if !scale.is_finite() || scale < 1e-3 {
        return None;
    }
    Some([a, b, px - a * ux + b * uy, py - b * ux - a * uy])
}

/// The picture at a place between pixels; black outside.
fn at(rgb: &RgbImage, x: f32, y: f32) -> [f32; 3] {
    let (left, top) = (x.floor(), y.floor());
    let (fx, fy) = (x - left, y - top);
    let mut out = [0.0; 3];
    for (dx, dy, part) in [
        (0, 0, (1.0 - fx) * (1.0 - fy)),
        (1, 0, fx * (1.0 - fy)),
        (0, 1, (1.0 - fx) * fy),
        (1, 1, fx * fy),
    ] {
        #[allow(clippy::cast_possible_truncation)]
        let (px, py) = (left as i64 + dx, top as i64 + dy);
        let pixel = u32::try_from(px)
            .ok()
            .zip(u32::try_from(py).ok())
            .and_then(|(px, py)| rgb.get_pixel_checked(px, py));
        if let Some(p) = pixel {
            for c in 0..3 {
                out[c] += f32::from(p[c]) * part;
            }
        }
    }
    out
}

/// The model's input: the face turned upright. None when its points make no
/// face.
pub fn tensor(rgb: &RgbImage, marks: &Marks) -> Option<([usize; 4], Vec<f32>)> {
    let [a, b, c, d] = onto(marks)?;
    // A large face is averaged down, not sampled here and there.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = (a.hypot(b).ceil() as usize).clamp(1, 8);
    let side = SIDE as usize;
    let plane = side * side;
    let mut data = vec![0.0; 3 * plane];
    let share = 1.0 / (steps * steps) as f32;
    let offset = |i: usize| (i as f32 + 0.5) / steps as f32 - 0.5;
    for row in 0..side {
        for column in 0..side {
            for i in 0..steps * steps {
                let u = column as f32 + offset(i % steps);
                let v = row as f32 + offset(i / steps);
                let p = at(rgb, a * u - b * v + c, b * u + a * v + d);
                for (channel, value) in p.iter().enumerate() {
                    data[channel * plane + row * side + column] += value * share;
                }
            }
        }
    }
    Some(([1, 3, side, side], data))
}

/// The model's answer at length 1. None when it is damaged.
pub fn vector(raw: &[f32]) -> Option<Vec<f32>> {
    let length = raw.iter().map(|v| v * v).sum::<f32>().sqrt();
    (raw.len() == DIM && length.is_finite() && length > 0.0)
        .then(|| raw.iter().map(|v| v / length).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model's points turned by `angle`, `scale` times as large.
    fn placed(angle: f32, scale: f32, (x, y): (f32, f32)) -> Marks {
        let (s, c) = angle.sin_cos();
        MARKS.map(|(u, v)| (scale * (c * u - s * v) + x, scale * (s * u + c * v) + y))
    }

    #[test]
    fn a_turned_face_is_put_where_the_model_expects_it() {
        let marks = placed(0.5, 2.5, (100.0, 40.0));
        let [a, b, c, d] = onto(&marks).unwrap();
        for (from, to) in MARKS.iter().zip(&marks) {
            let x = a * from.0 - b * from.1 + c;
            let y = b * from.0 + a * from.1 + d;
            assert!((x - to.0).abs() < 1e-2 && (y - to.1).abs() < 1e-2);
        }
        assert!(onto(&[(3.0, 3.0); 5]).is_none());
        assert!(onto(&[(f32::NAN, 3.0); 5]).is_none());
    }

    #[test]
    fn the_input_is_red_first_and_black_outside_the_picture() {
        let rgb = RgbImage::from_pixel(112, 56, image::Rgb([10, 20, 30]));
        let (shape, data) = tensor(&rgb, &MARKS).unwrap();
        assert_eq!(shape, [1, 3, 112, 112]);
        let plane = 112 * 112;
        let near = |at: usize, v: f32| (data[at] - v).abs() < 0.01;
        assert!(near(0, 10.0) && near(plane, 20.0) && near(2 * plane, 30.0));
        assert!(near(60 * 112 + 5, 0.0), "below the picture");
    }

    #[test]
    fn an_answer_has_length_one_or_is_refused() {
        let v = vector(&[2.0; DIM]).unwrap();
        assert!((v.iter().map(|x| x * x).sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(vector(&[0.0; DIM]).is_none());
        assert!(vector(&[1.0; 5]).is_none());
        assert!(vector(&[f32::NAN; DIM]).is_none());
    }
}
