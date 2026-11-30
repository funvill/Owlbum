//! Geometry, tone and colour: `edit_plan`, `tone_table`, `colour_matrix`,
//! `apply_light`, `auto_colour`, and the drawing rules the page's
//! `EditedImage` follows (docs/06-editing-and-file-actions.md, "Geometry",
//! "Tone", "Colour", "Auto", "How the page draws a plan").
//!
//! Every number that turns an edit into pixels is computed here. The page
//! draws with the plan Rust gives it; the renderer follows the same plan.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::model::{Colour, Mono, PhotoEdit, Tone, edit_key, round4};

/// A size in whole pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PlanSize {
    pub w: u32,
    pub h: u32,
}

/// A rectangle in whole pixels inside the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PlanCrop {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// Light and colour as one 3×3 matrix plus an offset, on sRGB-encoded
/// values from 0 to 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ColourMatrix {
    /// Nine numbers, row-major.
    pub m: Vec<f64>,
    /// Three numbers, one per channel.
    pub offset: Vec<f64>,
    /// The 20 values of an SVG `feColorMatrix` of type `matrix`, each
    /// rounded to six decimal places.
    pub svg: Vec<f64>,
}

/// The tone step as one lookup table for R, G and B, on sRGB-encoded
/// values from 0 to 1, applied by the SVG `feComponentTransfer` `table`
/// rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ToneTable {
    /// [`TONE_TABLE_LEN`] numbers: `t(i / 64)`, each from 0 to 1, rounded
    /// to six decimal places.
    pub values: Vec<f64>,
}

/// The number of values in a tone table.
pub const TONE_TABLE_LEN: usize = 65;

/// How to draw one edit of one photo, in whole pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct EditPlan {
    /// `edit_key` of the edit: equal edits share it.
    pub key: String,
    /// The upright picture's size.
    pub pic: PlanSize,
    /// Mirror left to right first.
    pub flip: bool,
    /// Degrees clockwise: the quarter turn plus the straighten angle.
    pub angle: f64,
    /// The frame, centred on the turned picture's centre.
    pub frame: PlanSize,
    /// The crop inside the frame.
    pub crop: PlanCrop,
    /// The output's size: the crop's.
    pub out: PlanSize,
    /// None when the colour step changes nothing.
    pub colour: Option<ColourMatrix>,
    /// None when the tone step changes nothing. Applied before `colour`.
    pub tone: Option<ToneTable>,
}

impl EditPlan {
    /// True when the plan changes any pixel's value (tone or colour).
    pub fn changes_light(&self) -> bool {
        self.colour.is_some() || self.tone.is_some()
    }
}

/// The picture's size after a quarter turn.
pub fn turned_size(w: u32, h: u32, rotate: u16) -> (u32, u32) {
    if rotate == 90 || rotate == 270 {
        (h, w)
    } else {
        (w, h)
    }
}

/// How much the turned picture shrinks to give the frame: the largest
/// centred rectangle of the same shape inside the picture turned by `deg`.
pub fn straighten_scale(w: f64, h: f64, deg: f64) -> f64 {
    let a = deg.abs().to_radians();
    let (s, c) = (a.sin(), a.cos());
    let k = (w / (w * c + h * s)).min(h / (w * s + h * c));
    k.min(1.0)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn round_px(v: f64) -> i64 {
    v.round() as i64
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_u32(v: i64) -> u32 {
    u32::try_from(v.max(0)).unwrap_or(u32::MAX)
}

/// The plan of `e` for an upright photo of `w × h`. With `whole` the crop
/// is ignored, so the plan shows the whole frame (edit mode's stage).
pub fn edit_plan(w: u32, h: u32, e: &PhotoEdit, whole: bool) -> EditPlan {
    let (tw, th) = turned_size(w.max(1), h.max(1), e.rotate);
    let k = straighten_scale(f64::from(tw), f64::from(th), e.straighten);
    let fw = round_px(f64::from(tw) * k).max(1);
    let fh = round_px(f64::from(th) * k).max(1);
    let (left, top, width, height) = if whole {
        (0, 0, fw, fh)
    } else {
        let c = e.crop;
        let left = round_px(c.x * fw as f64).clamp(0, fw - 1);
        let top = round_px(c.y * fh as f64).clamp(0, fh - 1);
        let width = round_px(c.w * fw as f64).clamp(1, fw - left);
        let height = round_px(c.h * fh as f64).clamp(1, fh - top);
        (left, top, width, height)
    };
    EditPlan {
        key: edit_key(e),
        pic: PlanSize { w, h },
        flip: e.flip,
        angle: round4(f64::from(e.rotate) + e.straighten),
        frame: PlanSize {
            w: to_u32(fw),
            h: to_u32(fh),
        },
        crop: PlanCrop {
            left: to_u32(left),
            top: to_u32(top),
            width: to_u32(width),
            height: to_u32(height),
        },
        out: PlanSize {
            w: to_u32(width),
            h: to_u32(height),
        },
        colour: (!e.colour.is_none()).then(|| colour_matrix(&e.colour)),
        tone: tone_table(&e.tone).map(|values| ToneTable { values }),
    }
}

/// The tone function `t(v)` of docs/06, "Tone", on one value from 0 to 1.
pub fn tone_value(tone: &Tone, v: f64) -> f64 {
    // Exposure: a gain of two to the power of a stop per 50.
    let mut v = v * 2f64.powf(tone.exposure / 50.0);
    // Levels: input black and white to 0 and 1, then gamma.
    let l = tone.levels;
    v = ((v - l.black) / (l.white - l.black))
        .clamp(0.0, 1.0)
        .powf(1.0 / l.gamma);
    // Whites and blacks: the ends move by up to a quarter of the range.
    let lo = 0.25 * tone.blacks / 100.0;
    let hi = 1.0 + 0.25 * tone.whites / 100.0;
    v = (lo + v * (hi - lo)).clamp(0.0, 1.0);
    // Shadows and highlights: lifts or cuts weighted to each end, which
    // keep 0 and 1 and never reverse the order of two values.
    let s = tone.shadows / 100.0;
    v += s * v * (1.0 - v) * (1.0 - v);
    let h = tone.highlights / 100.0;
    v += h * v * v * (1.0 - v);
    if !tone.curve.is_empty() {
        v = curve_value(&tone.curve, v);
    }
    v.clamp(0.0, 1.0)
}

/// The monotone cubic (Fritsch–Carlson) through the curve's points, with
/// the corners (0, 0) and (1, 1) added when the first point is right of 0
/// or the last left of 1.
fn curve_value(curve: &[[f64; 2]], v: f64) -> f64 {
    let mut p: Vec<[f64; 2]> = Vec::with_capacity(curve.len() + 2);
    if curve[0][0] > 0.0 {
        p.push([0.0, 0.0]);
    }
    p.extend_from_slice(curve);
    if p[p.len() - 1][0] < 1.0 {
        p.push([1.0, 1.0]);
    }
    let n = p.len();
    let d: Vec<f64> = p
        .windows(2)
        .map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]))
        .collect();
    let mut m = vec![0.0; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for k in 1..n - 1 {
        m[k] = if d[k - 1] * d[k] > 0.0 {
            (d[k - 1] + d[k]) / 2.0
        } else {
            0.0
        };
    }
    for k in 0..n - 1 {
        if d[k] == 0.0 {
            m[k] = 0.0;
            m[k + 1] = 0.0;
            continue;
        }
        let (a, b) = (m[k] / d[k], m[k + 1] / d[k]);
        let r = a * a + b * b;
        if r > 9.0 {
            let tau = 3.0 / r.sqrt();
            m[k] = tau * a * d[k];
            m[k + 1] = tau * b * d[k];
        }
    }
    let k = p.windows(2).position(|w| v <= w[1][0]).unwrap_or(n - 2);
    let (x0, y0, x1, y1) = (p[k][0], p[k][1], p[k + 1][0], p[k + 1][1]);
    let hgt = x1 - x0;
    let t = ((v - x0) / hgt).clamp(0.0, 1.0);
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * y0
        + (t3 - 2.0 * t2 + t) * hgt * m[k]
        + (-2.0 * t3 + 3.0 * t2) * y1
        + (t3 - t2) * hgt * m[k + 1]
}

/// The tone step as [`TONE_TABLE_LEN`] values `t(i / 64)`, each clamped to
/// 0..1 and rounded to six decimal places; None when it changes nothing.
pub fn tone_table(tone: &Tone) -> Option<Vec<f64>> {
    if tone.is_none() {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let last = (TONE_TABLE_LEN - 1) as f64;
    Some(
        (0..TONE_TABLE_LEN)
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let v = i as f64 / last;
                round6(tone_value(tone, v).clamp(0.0, 1.0))
            })
            .collect(),
    )
}

/// One value through a table by the SVG `feComponentTransfer` `table`
/// rule: with `n = len - 1` and `k = min(floor(v × n), n - 1)`, `T[k] +
/// (v × n - k) × (T[k + 1] - T[k])`.
pub fn apply_table(table: &[f64], v: f64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let n = (table.len() - 1) as f64;
    let x = v.clamp(0.0, 1.0) * n;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let k = (x.floor() as usize).min(table.len() - 2);
    #[allow(clippy::cast_precision_loss)]
    let f = x - k as f64;
    table[k] + f * (table[k + 1] - table[k])
}

/// Rec. 709 luma weights.
const LUMA: [f64; 3] = [0.2126, 0.7152, 0.0722];

fn tidy(v: f64) -> f64 {
    if v.abs() < 1e-12 { 0.0 } else { v }
}

fn round6(v: f64) -> f64 {
    let r = (v * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

/// Sepia's tone colour: white becomes this warm off-white.
pub const SEPIA: [f64; 3] = [1.0, 0.89, 0.72];

/// The colour step as one matrix and offset, in the order brightness,
/// contrast, saturation, warmth, tint, mono.
pub fn colour_matrix(c: &Colour) -> ColourMatrix {
    let b = (c.brightness / 100.0) * 0.4;
    let k = (1.0 + c.contrast / 100.0).max(0.0);
    let s = 1.0 + c.saturation / 100.0;
    let w = c.warmth / 100.0;
    let t = c.tint / 100.0;
    // Warmth scales red and blue, tint green; each is 1 at 0.
    let scale = [1.0 + 0.15 * w, 1.0 - 0.15 * t, 1.0 - 0.15 * w];
    let mut m = vec![0.0; 9];
    for r in 0..3 {
        for j in 0..3 {
            let diag = if r == j { s } else { 0.0 };
            m[r * 3 + j] = scale[r] * k * ((1.0 - s) * LUMA[j] + diag);
        }
    }
    let o = k * b + 0.5 * (1.0 - k);
    let mut offset: Vec<f64> = scale.iter().map(|sr| sr * o).collect();
    if c.mono != Mono::Off {
        // Every row becomes the luma of the rows before it, so the result
        // is grey; sepia then tints that grey.
        let tone = if c.mono == Mono::Sepia {
            SEPIA
        } else {
            [1.0; 3]
        };
        let grey: Vec<f64> = (0..3)
            .map(|j| (0..3).map(|r| LUMA[r] * m[r * 3 + j]).sum())
            .collect();
        let grey_o: f64 = (0..3).map(|r| LUMA[r] * offset[r]).sum();
        for r in 0..3 {
            for j in 0..3 {
                m[r * 3 + j] = tone[r] * grey[j];
            }
            offset[r] = tone[r] * grey_o;
        }
    }
    let m: Vec<f64> = m.into_iter().map(tidy).collect();
    let offset: Vec<f64> = offset.into_iter().map(tidy).collect();
    let mut svg = Vec::with_capacity(20);
    for r in 0..3 {
        svg.extend([m[r * 3], m[r * 3 + 1], m[r * 3 + 2], 0.0, offset[r]].map(round6));
    }
    svg.extend([0.0, 0.0, 0.0, 1.0, 0.0]);
    ColourMatrix { m, offset, svg }
}

/// Applies a plan's light to one sRGB-encoded pixel, values 0 to 1: the
/// tone table, then the colour matrix, in f64 with no rounding between
/// them, clamped to 0..1. The renderer, `preview_reference` and the tests
/// all use this one function.
pub fn apply_light(plan: &EditPlan, rgb: [f64; 3]) -> [f64; 3] {
    let rgb = match &plan.tone {
        Some(t) => rgb.map(|v| apply_table(&t.values, v)),
        None => rgb,
    };
    match &plan.colour {
        Some(cm) => apply_matrix(cm, rgb),
        None => rgb.map(|v| v.clamp(0.0, 1.0)),
    }
}

/// Applies a colour matrix to one sRGB-encoded pixel, values 0 to 1.
fn apply_matrix(cm: &ColourMatrix, rgb: [f64; 3]) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (r, o) in out.iter_mut().enumerate() {
        let v = cm.m[r * 3] * rgb[0]
            + cm.m[r * 3 + 1] * rgb[1]
            + cm.m[r * 3 + 2] * rgb[2]
            + cm.offset[r];
        *o = v.clamp(0.0, 1.0);
    }
    out
}

/// A photo's statistics for Auto: the mean and standard deviation of R,
/// G and B in levels from 0 to 255.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct ColourStats {
    pub mean: [f64; 3],
    pub stdev: [f64; 3],
}

/// Sets the four sliders from the photo's own statistics, each within ±60;
/// saturation is always 0.
pub fn auto_colour(stats: &ColourStats) -> Colour {
    let ok = |v: f64| if v.is_finite() { v } else { 0.0 };
    let [r, g, b] = stats.mean.map(ok);
    let [sr, sg, sb] = stats.stdev.map(|v| ok(v).max(0.0));
    let mean_l = LUMA[0] * r + LUMA[1] * g + LUMA[2] * b;
    let spread = LUMA[0] * sr + LUMA[1] * sg + LUMA[2] * sb;
    let limit = |v: f64| {
        let r = v.clamp(-60.0, 60.0).round();
        if r == 0.0 { 0.0 } else { r }
    };
    Colour {
        brightness: limit((118.0 - mean_l) / 1.02),
        contrast: limit((55.0 / spread.max(1.0) - 1.0) * 100.0),
        saturation: 0.0,
        warmth: if r + b < 1.0 {
            0.0
        } else {
            limit((b - r) / (0.15 * (r + b)) * 100.0)
        },
        ..Colour::NONE
    }
}

/// How a box is filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// The whole output fits inside the box (preview, viewer, edit stage).
    Contain,
    /// The output covers the box; the box cuts the overflow (tiles).
    Cover,
}

/// What `EditedImage` sets, as text, for a plan in a box.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Drawn {
    /// The outer element's width and height.
    pub outer_w: f64,
    pub outer_h: f64,
    /// The `<img>`'s width and height.
    pub img_w: f64,
    pub img_h: f64,
    /// The `<img>`'s CSS transform.
    pub transform: String,
    /// The `feColorMatrix`'s `values` attribute; None without a colour
    /// change.
    pub filter: Option<String>,
    /// The `tableValues` of the `feFuncR`, `feFuncG` and `feFuncB`; None
    /// without a tone change.
    pub tone: Option<String>,
}

/// Numbers as an SVG attribute: each as Rust and JavaScript write it,
/// separated by spaces.
fn svg_list(values: &[f64]) -> String {
    values
        .iter()
        .map(|v| format!("{v}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Writes a number as the page does: four decimal places, no `-0`.
fn css(v: f64) -> String {
    format!("{}", round4(v))
}

/// The drawing rules of `EditedImage` (docs/06, "How the page draws a
/// plan"). The page test reads the fixtures this produces and must give
/// the same text.
pub fn draw(plan: &EditPlan, box_w: f64, box_h: f64, fit: Fit) -> Drawn {
    let ow = f64::from(plan.out.w);
    let oh = f64::from(plan.out.h);
    let f = match fit {
        Fit::Contain => (box_w / ow).min(box_h / oh),
        Fit::Cover => (box_w / ow).max(box_h / oh),
    };
    let width = f64::from(plan.pic.w) * f;
    let height = f64::from(plan.pic.h) * f;
    let tx = (f64::from(plan.frame.w) / 2.0 - f64::from(plan.crop.left)) * f;
    let ty = (f64::from(plan.frame.h) / 2.0 - f64::from(plan.crop.top)) * f;
    let mut transform = format!(
        "translate({}px, {}px) rotate({}deg)",
        css(tx),
        css(ty),
        css(plan.angle)
    );
    if plan.flip {
        transform.push_str(" scaleX(-1)");
    }
    transform.push_str(&format!(
        " translate({}px, {}px)",
        css(-width / 2.0),
        css(-height / 2.0)
    ));
    Drawn {
        outer_w: round4(ow * f),
        outer_h: round4(oh * f),
        img_w: round4(width),
        img_h: round4(height),
        transform,
        filter: plan.colour.as_ref().map(|c| svg_list(&c.svg)),
        tone: plan.tone.as_ref().map(|t| svg_list(&t.values)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::model::{CropRect, IDENTITY, Levels};

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn straighten_scale_by_hand() {
        assert_eq!(straighten_scale(3.0, 2.0, 0.0), 1.0);
        // 3:2 at 10°: min(3 / (3c + 2s), 2 / (3s + 2c)).
        let (s, c) = (10f64.to_radians().sin(), 10f64.to_radians().cos());
        let want = (3.0 / (3.0 * c + 2.0 * s)).min(2.0 / (3.0 * s + 2.0 * c));
        assert!(close(straighten_scale(3000.0, 2000.0, 10.0), want));
        assert!(close(straighten_scale(3000.0, 2000.0, -10.0), want));
        assert!((want - 0.803_0).abs() < 1e-3, "{want}");
        // 1:1 at 45°: 1 / √2.
        assert!(close(straighten_scale(1.0, 1.0, 45.0), 1.0 / 2f64.sqrt()));
        // 3:2 at 45°: 2 / (5 / √2).
        assert!(close(
            straighten_scale(3.0, 2.0, 45.0),
            2.0 * 2f64.sqrt() / 5.0
        ));
    }

    #[test]
    fn plans_at_each_quarter_turn() {
        for (rotate, fw, fh) in [
            (0, 3000, 2000),
            (90, 2000, 3000),
            (180, 3000, 2000),
            (270, 2000, 3000),
        ] {
            let p = edit_plan(3000, 2000, &PhotoEdit { rotate, ..IDENTITY }, false);
            assert_eq!(p.pic, PlanSize { w: 3000, h: 2000 });
            assert_eq!(p.frame, PlanSize { w: fw, h: fh });
            assert_eq!(p.out, PlanSize { w: fw, h: fh });
            assert_eq!(p.angle, f64::from(rotate));
            assert_eq!(
                p.crop,
                PlanCrop {
                    left: 0,
                    top: 0,
                    width: fw,
                    height: fh
                }
            );
            assert!(p.colour.is_none());
        }
    }

    #[test]
    fn the_crop_clamps_and_the_output_is_never_empty() {
        let e = PhotoEdit {
            crop: CropRect {
                x: 0.99,
                y: 0.99,
                w: 0.01,
                h: 0.01,
            },
            ..IDENTITY
        };
        let p = edit_plan(3000, 2000, &e, false);
        assert_eq!(
            p.crop,
            PlanCrop {
                left: 2970,
                top: 1980,
                width: 30,
                height: 20
            }
        );
        let p = edit_plan(10, 10, &e, false);
        assert_eq!(
            p.crop,
            PlanCrop {
                left: 9,
                top: 9,
                width: 1,
                height: 1
            }
        );
        let p = edit_plan(10, 10, &e, true);
        assert_eq!(p.out, PlanSize { w: 10, h: 10 }, "whole ignores the crop");
        let p = edit_plan(
            1,
            1,
            &PhotoEdit {
                straighten: 45.0,
                ..IDENTITY
            },
            false,
        );
        assert_eq!(p.out, PlanSize { w: 1, h: 1 });
    }

    #[test]
    fn the_colour_check_table() {
        let id = colour_matrix(&Colour::NONE);
        assert_eq!(id.m, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(id.offset, [0.0, 0.0, 0.0]);
        let b = colour_matrix(&Colour {
            brightness: 50.0,
            ..Colour::NONE
        });
        assert_eq!(b.m, id.m);
        assert!(b.offset.iter().all(|o| close(*o, 0.2)));
        let c = colour_matrix(&Colour {
            contrast: -100.0,
            ..Colour::NONE
        });
        assert!(c.m.iter().all(|v| *v == 0.0));
        assert!(c.offset.iter().all(|o| close(*o, 0.5)));
        let s = colour_matrix(&Colour {
            saturation: -100.0,
            ..Colour::NONE
        });
        for r in 0..3 {
            for j in 0..3 {
                assert!(close(s.m[r * 3 + j], LUMA[j]));
            }
        }
        let w = colour_matrix(&Colour {
            warmth: 100.0,
            ..Colour::NONE
        });
        assert!(close(w.m[0], 1.15) && close(w.m[4], 1.0) && close(w.m[8], 0.85));
        assert_eq!(w.svg.len(), 20);
        assert_eq!(&w.svg[15..], &[0.0, 0.0, 0.0, 1.0, 0.0]);
        // The same as the four steps one after another.
        let all = Colour {
            brightness: 20.0,
            contrast: 30.0,
            saturation: -40.0,
            warmth: 50.0,
            ..Colour::NONE
        };
        let cm = colour_matrix(&all);
        let px = [0.2, 0.5, 0.7];
        let step = px.map(|v| 1.3 * (v + 0.08 - 0.5) + 0.5);
        let l = LUMA[0] * step[0] + LUMA[1] * step[1] + LUMA[2] * step[2];
        let sat = step.map(|v| 0.6 * v + 0.4 * l);
        let want = [sat[0] * 1.075, sat[1], sat[2] * 0.925].map(|v| v.clamp(0.0, 1.0));
        let got = apply_matrix(&cm, px);
        for i in 0..3 {
            assert!(close(got[i], want[i]), "{got:?} {want:?}");
        }
    }

    fn tone(f: impl FnOnce(&mut Tone)) -> Tone {
        let mut t = Tone::NONE;
        f(&mut t);
        t
    }

    #[test]
    fn the_tone_check_table() {
        assert_eq!(tone_table(&Tone::NONE), None);
        // Exposure +50 is a gain of 2; -50 halves.
        let t = tone(|t| t.exposure = 50.0);
        assert!(close(tone_value(&t, 0.25), 0.5));
        assert!(close(tone_value(&t, 0.75), 1.0), "clipped");
        assert!(close(tone_value(&tone(|t| t.exposure = -50.0), 0.5), 0.25));
        assert!(close(tone_value(&tone(|t| t.exposure = 100.0), 0.2), 0.8));
        // Levels: black 0.1 maps 0.1 to 0; white 0.9 maps 0.9 to 1; gamma 2
        // maps 0.25 to 0.5.
        let l = |black, white, gamma| {
            tone(|t| {
                t.levels = Levels {
                    black,
                    white,
                    gamma,
                }
            })
        };
        assert!(close(tone_value(&l(0.1, 1.0, 1.0), 0.1), 0.0));
        assert!(close(tone_value(&l(0.1, 1.0, 1.0), 0.55), 0.5));
        assert!(close(tone_value(&l(0.0, 0.9, 1.0), 0.9), 1.0));
        assert!(close(tone_value(&l(0.0, 1.0, 2.0), 0.25), 0.5));
        // Whites +100 brings 0.8 to 1; whites -100 brings 1 to 0.75; blacks
        // +100 lifts 0 to 0.25; blacks -100 brings 0.2 to 0.
        assert!(close(tone_value(&tone(|t| t.whites = 100.0), 0.8), 1.0));
        assert!(close(tone_value(&tone(|t| t.whites = -100.0), 1.0), 0.75));
        assert!(close(tone_value(&tone(|t| t.blacks = 100.0), 0.0), 0.25));
        assert!(close(tone_value(&tone(|t| t.blacks = -100.0), 0.2), 0.0));
        // Shadows +100 lifts 1/3 by 4/27; highlights -100 cuts 2/3 by 4/27;
        // both keep 0 and 1.
        let s = tone(|t| t.shadows = 100.0);
        assert!(close(tone_value(&s, 1.0 / 3.0), 1.0 / 3.0 + 4.0 / 27.0));
        let h = tone(|t| t.highlights = -100.0);
        assert!(close(tone_value(&h, 2.0 / 3.0), 2.0 / 3.0 - 4.0 / 27.0));
        for t in [&s, &h] {
            assert!(close(tone_value(t, 0.0), 0.0) && close(tone_value(t, 1.0), 1.0));
        }
        // The curve goes through its points, adds the corners, and keeps
        // order.
        let c = tone(|t| t.curve = vec![[0.25, 0.4], [0.75, 0.9]]);
        assert!(close(tone_value(&c, 0.25), 0.4) && close(tone_value(&c, 0.75), 0.9));
        assert!(close(tone_value(&c, 0.0), 0.0) && close(tone_value(&c, 1.0), 1.0));
        let flat = tone(|t| t.curve = vec![[0.0, 0.3], [1.0, 0.3]]);
        assert!(close(tone_value(&flat, 0.7), 0.3));
        // Every slider at its ends gives a rising function.
        for t in [
            tone(|t| t.shadows = -100.0),
            tone(|t| t.shadows = 100.0),
            tone(|t| t.highlights = 100.0),
            tone(|t| t.highlights = -100.0),
            tone(|t| t.curve = vec![[0.1, 0.0], [0.2, 0.9], [0.9, 0.95]]),
        ] {
            let table = tone_table(&t).unwrap();
            assert_eq!(table.len(), TONE_TABLE_LEN);
            assert!(table.windows(2).all(|w| w[1] >= w[0]), "{t:?} {table:?}");
            assert!(table.iter().all(|v| (0.0..=1.0).contains(v)));
        }
        let table = tone_table(&tone(|t| t.exposure = 50.0)).unwrap();
        assert_eq!(table[16], 0.5);
        assert_eq!(table[64], 1.0);
        assert!(table.iter().all(|v| *v == round6(*v)), "six decimals");
    }

    #[test]
    fn a_table_follows_the_svg_rule() {
        let t = [0.0, 0.5, 0.6];
        assert!(close(apply_table(&t, 0.0), 0.0));
        assert!(close(apply_table(&t, 0.25), 0.25));
        assert!(close(apply_table(&t, 0.5), 0.5));
        assert!(close(apply_table(&t, 0.75), 0.55));
        assert!(close(apply_table(&t, 1.0), 0.6), "k is at most n - 1");
        let plan = edit_plan(
            10,
            10,
            &PhotoEdit {
                tone: tone(|t| t.exposure = 50.0),
                colour: Colour {
                    brightness: 25.0,
                    ..Colour::NONE
                },
                ..IDENTITY
            },
            false,
        );
        // Tone first (0.2 to 0.4), then the matrix (+0.1).
        let got = apply_light(&plan, [0.2, 0.3, 0.6]);
        assert!(
            close(got[0], 0.5) && close(got[1], 0.7) && close(got[2], 1.0),
            "{got:?}"
        );
    }

    #[test]
    fn tint_and_mono_in_the_matrix() {
        let t = colour_matrix(&Colour {
            tint: 100.0,
            ..Colour::NONE
        });
        assert!(close(t.m[0], 1.0) && close(t.m[4], 0.85) && close(t.m[8], 1.0));
        let bw = colour_matrix(&Colour {
            mono: Mono::Bw,
            ..Colour::NONE
        });
        for r in 0..3 {
            for j in 0..3 {
                assert!(close(bw.m[r * 3 + j], LUMA[j]));
            }
        }
        let sepia = colour_matrix(&Colour {
            mono: Mono::Sepia,
            ..Colour::NONE
        });
        let white = apply_matrix(&sepia, [1.0; 3]);
        for i in 0..3 {
            assert!(close(white[i], SEPIA[i]), "{white:?}");
        }
        // Mono comes after warmth: a warmed grey is still grey.
        let warm_bw = colour_matrix(&Colour {
            warmth: 80.0,
            mono: Mono::Bw,
            ..Colour::NONE
        });
        let px = apply_matrix(&warm_bw, [0.2, 0.5, 0.7]);
        assert!(close(px[0], px[1]) && close(px[1], px[2]));
    }

    #[test]
    fn auto_colour_rules() {
        let stats = |m: f64, s: f64| ColourStats {
            mean: [m; 3],
            stdev: [s; 3],
        };
        assert!(auto_colour(&stats(40.0, 55.0)).brightness > 0.0, "dark");
        assert!(auto_colour(&stats(118.0, 10.0)).contrast > 0.0, "flat");
        let blue = ColourStats {
            mean: [100.0, 118.0, 140.0],
            stdev: [55.0; 3],
        };
        assert!(auto_colour(&blue).warmth > 0.0, "a blue cast warms");
        assert_eq!(auto_colour(&stats(118.0, 55.0)), Colour::NONE, "balanced");
        for c in [
            auto_colour(&stats(0.0, 0.0)),
            auto_colour(&stats(255.0, 0.0)),
        ] {
            for v in c.values() {
                assert!(v.is_finite() && v.abs() <= 60.0, "{c:?}");
            }
            assert_eq!(c.saturation, 0.0);
        }
        let nan = ColourStats {
            mean: [f64::NAN; 3],
            stdev: [-1.0; 3],
        };
        assert!(auto_colour(&nan).values().iter().all(|v| v.is_finite()));
    }

    #[test]
    fn drawing_follows_the_rules() {
        let p = edit_plan(
            4,
            2,
            &PhotoEdit {
                rotate: 90,
                flip: true,
                ..IDENTITY
            },
            false,
        );
        let d = draw(&p, 10.0, 10.0, Fit::Contain);
        // out is 2 × 4; contain gives f = 2.5.
        assert_eq!(
            (d.outer_w, d.outer_h, d.img_w, d.img_h),
            (5.0, 10.0, 10.0, 5.0)
        );
        assert_eq!(
            d.transform,
            "translate(2.5px, 5px) rotate(90deg) scaleX(-1) translate(-5px, -2.5px)"
        );
        assert_eq!(d.filter, None);
        let d = draw(&p, 10.0, 10.0, Fit::Cover);
        assert_eq!((d.outer_w, d.outer_h), (10.0, 20.0));
    }
}
