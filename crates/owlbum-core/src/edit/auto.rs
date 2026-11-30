//! `edit_auto`: Auto's light and colour from the photo's own statistics
//! (docs/06-editing-and-file-actions.md, "Auto").
//!
//! The statistics are measured on the medium thumbnail: sRGB, the whole
//! upright photo, with no edit applied. The whole photo is used, not the
//! crop, so Auto gives the same answer before and after cropping.

use image::RgbImage;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::model::{Colour, Levels, Tone};
use super::plan::{LUMA, tone_value};
use crate::error::{AppError, AppResult};
use crate::text;
use crate::thumbs::{Kind, Photo, Thumbs};

/// A photo's statistics for Auto, each from 0 to 1 (sRGB-encoded).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct AutoStats {
    /// The luminance below which 0.5 % of the pixels lie.
    pub low: f64,
    /// The median luminance.
    pub median: f64,
    /// The luminance below which 99.5 % of the pixels lie.
    pub high: f64,
    /// The mean R, G and B of the middle tones: the pixels whose luminance
    /// lies from the 5 % point to the 95 % point.
    pub mid: [f64; 3],
}

/// What Auto sets. The page takes every field except `colour.mono` and
/// `tone.curve`, which are always off and empty here, and keeps the rest
/// of its draft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct AutoLight {
    pub colour: Colour,
    pub tone: Tone,
}

/// Where Auto puts the median luminance: middle grey in sRGB.
pub const MIDDLE_GREY: f64 = 0.46;

/// How far the median may sit from [`MIDDLE_GREY`] after exposure, whites
/// and blacks before the levels gamma moves.
const MEDIAN_BAND: f64 = 0.05;

/// A photo whose 0.5 % and 99.5 % points are closer than this is flat:
/// Auto leaves its tone alone.
pub const FLAT_RANGE: f64 = 0.02;

/// The levels gamma Auto sets lies in this range.
pub const AUTO_GAMMA: (f64, f64) = (0.5, 2.0);

/// No slider Auto sets moves further than this either way.
pub const AUTO_MAX: f64 = 60.0;

/// The fraction of the range the Whites and Blacks sliders move an end at
/// [`AUTO_MAX`]: 0.25 at 100.
const ENDS_MAX: f64 = 0.25 * AUTO_MAX / 100.0;

/// The luminance of an 8-bit pixel, 0 to 255.
fn luma(p: [u8; 3]) -> f64 {
    (0..3).map(|c| LUMA[c] * f64::from(p[c])).sum()
}

/// [`AutoStats`] of `img` in one pass: a 256-bin luminance histogram that
/// also sums R, G and B per bin. An empty picture gives all 0.
pub fn stats(img: &RgbImage) -> AutoStats {
    let mut count = [0u64; 256];
    let mut sums = [[0f64; 3]; 256];
    for p in img.pixels() {
        // In 0..=255 by construction; the cast cannot truncate.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let bin = luma(p.0).round().clamp(0.0, 255.0) as usize;
        count[bin] += 1;
        for c in 0..3 {
            sums[bin][c] += f64::from(p.0[c]);
        }
    }
    let n: u64 = count.iter().sum();
    if n == 0 {
        return AutoStats {
            low: 0.0,
            median: 0.0,
            high: 0.0,
            mid: [0.0; 3],
        };
    }
    // The first bin at which at least `p` of the pixels have been counted.
    #[allow(clippy::cast_precision_loss)]
    let point = |p: f64| -> usize {
        let need = p * n as f64;
        let mut seen = 0u64;
        for (i, k) in count.iter().enumerate() {
            seen += k;
            #[allow(clippy::cast_precision_loss)]
            if seen as f64 >= need {
                return i;
            }
        }
        255
    };
    #[allow(clippy::cast_precision_loss)]
    let level = |i: usize| i as f64 / 255.0;
    let (from, to) = (point(0.05), point(0.95));
    let mut mid_sum = [0f64; 3];
    let mut mid_n = 0u64;
    for i in from..=to {
        mid_n += count[i];
        for c in 0..3 {
            mid_sum[c] += sums[i][c];
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let mid = mid_sum.map(|s| s / mid_n.max(1) as f64 / 255.0);
    AutoStats {
        low: level(point(0.005)),
        median: level(point(0.5)),
        high: level(point(0.995)),
        mid,
    }
}

/// A slider value rounded towards 0 and limited to ±[`AUTO_MAX`], so a
/// rounded value never stretches further than the exact one.
fn towards_zero(v: f64) -> f64 {
    let r = v.clamp(-AUTO_MAX, AUTO_MAX).trunc();
    if r == 0.0 { 0.0 } else { r }
}

/// A slider value rounded and limited to ±[`AUTO_MAX`].
fn rounded(v: f64) -> f64 {
    let r = v.clamp(-AUTO_MAX, AUTO_MAX).round();
    if r == 0.0 { 0.0 } else { r }
}

/// Whites and blacks for exposed ends `l` and `h`: `v' = lo + s·v`
/// stretches them towards 0 and 1, by at most what the sliders reach at
/// ±[`AUTO_MAX`], and never past 0 or 1 (no new clipping). Returns
/// `(lo, s)`.
fn stretch(l: f64, h: f64) -> (f64, f64) {
    let s = (1.0 / (h - l).max(FLAT_RANGE))
        .min(1.0 + 2.0 * ENDS_MAX)
        .min((1.0 + ENDS_MAX) / (1.0 - l).max(1e-9))
        .min((1.0 + ENDS_MAX) / h.max(1e-9))
        .max(1.0);
    let floor = (-s * l).max(-ENDS_MAX).max(1.0 - ENDS_MAX - s);
    let ceil = (1.0 - s * h).min(ENDS_MAX).min(1.0 + ENDS_MAX - s);
    let lo = ((-s * l + 1.0 - s * h) / 2.0).clamp(floor, ceil.max(floor));
    (lo, s)
}

/// Auto's light and colour from the photo's statistics
/// (docs/06-editing-and-file-actions.md, "Auto"): exposure, levels gamma,
/// whites and blacks, warmth and tint. Everything else stays at its
/// default.
pub fn auto_light(stats: &AutoStats) -> AutoLight {
    let ok = |v: f64| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let (low, median, high) = (ok(stats.low), ok(stats.median), ok(stats.high));
    let mid = stats.mid.map(ok);
    let mut tone = Tone::NONE;
    if high - low >= FLAT_RANGE {
        // Exposure only brightens: the median towards middle grey, but
        // never the 99.5 % point past 1. Exposure and the stretch below
        // are both straight lines, so a darkening exposure would only be
        // stretched back out again; gamma darkens instead.
        let g = (MIDDLE_GREY / median.max(0.01)).clamp(1.0, 1.0 / high);
        let exposure = towards_zero(50.0 * g.log2());
        let g = 2f64.powf(exposure / 50.0);
        // The tone for a levels gamma: the exposed ends through the gamma,
        // then stretched by whites and blacks.
        let with_gamma = |gamma: f64| {
            let lift = |v: f64| (g * v).min(1.0).powf(1.0 / gamma);
            let (lo, s) = stretch(lift(low), lift(high));
            Tone {
                exposure,
                blacks: towards_zero(lo / 0.25 * 100.0),
                whites: towards_zero((lo + s - 1.0) / 0.25 * 100.0),
                levels: Levels {
                    gamma,
                    ..Levels::NONE
                },
                ..Tone::NONE
            }
        };
        // Gamma: when the median is still well away from middle grey, the
        // gamma that brings it there, within the limits. The median rises
        // with the gamma, so halving the range finds it.
        let median_with = |gamma: f64| tone_value(&with_gamma(gamma), median);
        let mut gamma = 1.0;
        if (median_with(1.0) - MIDDLE_GREY).abs() > MEDIAN_BAND {
            let (mut a, mut b) = (AUTO_GAMMA.0, AUTO_GAMMA.1);
            for _ in 0..30 {
                let c = (a + b) / 2.0;
                if median_with(c) < MIDDLE_GREY {
                    a = c;
                } else {
                    b = c;
                }
            }
            gamma = ((a + b) / 2.0 * 100.0).round() / 100.0;
        }
        tone = with_gamma(gamma);
    }
    // Warmth, then tint: grey world on the middle tones as the tone step
    // leaves them, so a neutral grey stays grey.
    let [r, g, b] = mid.map(|v| tone_value(&tone, v));
    let mut colour = Colour::NONE;
    if r + b >= 0.01 {
        colour.warmth = rounded((b - r) / (0.15 * (r + b)) * 100.0);
    }
    let w = colour.warmth / 100.0;
    let target = (r * (1.0 + 0.15 * w) + b * (1.0 - 0.15 * w)) / 2.0;
    if g >= 0.01 {
        colour.tint = rounded((1.0 - target / g) / 0.15 * 100.0);
    }
    AutoLight { colour, tone }
}

/// Auto for `photo`: its medium thumbnail (made first when it is not in
/// the cache) measured and passed to [`auto_light`]. `internal` when no
/// thumbnail can be made or read.
pub fn of_photo(thumbs: &Thumbs, photo: &Photo) -> AppResult<AutoLight> {
    let img = thumbs
        .thumbnail(photo, Kind::Medium)
        .as_deref()
        .and_then(|bytes| image::load_from_memory(bytes).ok())
        .ok_or_else(|| AppError::internal(text::edit::AUTO))?;
    Ok(auto_light(&stats(&img.to_rgb8())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::model::{IDENTITY, Mono, PhotoEdit};
    use crate::edit::plan::{apply_light, edit_plan};
    use image::Rgb;

    /// A picture whose luminance runs evenly from `from` to `to` (levels)
    /// across its width, in the colour `tint` scales each channel by.
    fn ramp(from: f64, to: f64, tint: [f64; 3]) -> RgbImage {
        RgbImage::from_fn(256, 8, |x, _| {
            let v = from + (to - from) * f64::from(x) / 255.0;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            Rgb(tint.map(|t| (v * t).round().clamp(0.0, 255.0) as u8))
        })
    }

    /// `img` with Auto's light applied, through the plan's tone table and
    /// colour matrix.
    fn with_auto(img: &RgbImage, auto: &AutoLight) -> RgbImage {
        let edit = PhotoEdit {
            colour: auto.colour,
            tone: auto.tone.clone(),
            ..IDENTITY
        };
        let plan = edit_plan(img.width(), img.height(), &edit, false);
        let mut out = img.clone();
        for p in out.pixels_mut() {
            let px = apply_light(&plan, p.0.map(|v| f64::from(v) / 255.0));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                p.0 = px.map(|v| (v * 255.0).round() as u8);
            }
        }
        out
    }

    /// How far the statistics are from Auto's targets: the ends from 0 and
    /// 1, the median from middle grey, and the middle tones from grey.
    fn misses(s: &AutoStats) -> (f64, f64, f64) {
        let grey = (s.mid[0] + s.mid[1] + s.mid[2]) / 3.0;
        let cast = s.mid.iter().map(|c| (c - grey).abs()).sum();
        (s.low + (1.0 - s.high), (s.median - MIDDLE_GREY).abs(), cast)
    }

    fn within_limits(a: &AutoLight) {
        let t = &a.tone;
        for v in a.colour.values().into_iter().chain([
            t.exposure,
            t.highlights,
            t.shadows,
            t.whites,
            t.blacks,
        ]) {
            assert!(v.is_finite() && v.abs() <= AUTO_MAX, "{a:?}");
        }
        assert_eq!(a.colour.brightness, 0.0);
        assert_eq!(a.colour.contrast, 0.0);
        assert_eq!(a.colour.saturation, 0.0);
        assert_eq!(a.colour.mono, Mono::Off);
        assert_eq!((t.levels.black, t.levels.white), (0.0, 1.0));
        assert!(
            (AUTO_GAMMA.0..=AUTO_GAMMA.1).contains(&t.levels.gamma),
            "{a:?}"
        );
        assert_eq!((t.shadows, t.highlights), (0.0, 0.0));
        assert!(t.curve.is_empty());
    }

    #[test]
    fn a_flat_picture_has_its_colour_everywhere() {
        let s = stats(&RgbImage::from_pixel(8, 4, Rgb([10, 118, 250])));
        let l = (0.2126 * 10.0 + 0.7152 * 118.0 + 0.0722 * 250.0_f64).round() / 255.0;
        assert_eq!((s.low, s.median, s.high), (l, l, l));
        assert!((s.mid[0] - 10.0 / 255.0).abs() < 1e-12);
        assert!((s.mid[2] - 250.0 / 255.0).abs() < 1e-12);
    }

    #[test]
    fn the_middle_tones_ignore_the_darkest_and_lightest_pixels() {
        // 2 % dark blue, 2 % white, the rest grey 100: the ends do not
        // count towards the middle tones.
        let img = RgbImage::from_fn(50, 4, |x, y| match (x, y) {
            (0..=3, 0) => Rgb([0, 0, 40]),
            (46..=49, 0) => Rgb([255, 255, 255]),
            _ => Rgb([100, 100, 100]),
        });
        let s = stats(&img);
        assert_eq!(s.mid, [100.0 / 255.0; 3]);
        assert_eq!(s.median, 100.0 / 255.0);
        assert_eq!(s.low, 3.0 / 255.0);
        assert_eq!(s.high, 1.0);
    }

    #[test]
    fn each_test_picture_comes_out_closer_to_the_targets() {
        let neutral = [1.0; 3];
        for (name, img) in [
            ("dark", ramp(5.0, 110.0, neutral)),
            ("bright", ramp(150.0, 255.0, neutral)),
            ("low contrast", ramp(80.0, 170.0, neutral)),
            ("blue cast", ramp(20.0, 220.0, [0.92, 1.0, 1.1])),
        ] {
            let before = stats(&img);
            let auto = auto_light(&before);
            within_limits(&auto);
            let after = stats(&with_auto(&img, &auto));
            let (b, a) = (misses(&before), misses(&after));
            match name {
                "blue cast" => {
                    assert!(auto.colour.warmth > 0.0, "{name}: {auto:?}");
                    assert!(a.2 < b.2 / 2.0, "{name}: cast {b:?} -> {a:?}");
                }
                _ => {
                    assert!(a.0 < b.0, "{name}: ends {b:?} -> {a:?}, {auto:?}");
                    assert!(a.1 < b.1, "{name}: median {b:?} -> {a:?}, {auto:?}");
                    assert!(a.2 <= 2.0 / 255.0, "{name}: grey stays grey {a:?}");
                }
            }
        }
    }

    #[test]
    fn a_dark_picture_is_exposed_up_and_a_bright_one_down() {
        let dark = auto_light(&stats(&ramp(5.0, 110.0, [1.0; 3])));
        assert!(dark.tone.exposure > 0.0, "{dark:?}");
        let bright = auto_light(&stats(&ramp(150.0, 255.0, [1.0; 3])));
        assert!(bright.tone.levels.gamma < 1.0, "{bright:?}");
    }

    #[test]
    fn a_dark_picture_with_a_lamp_still_brightens() {
        // 2 % of the pixels white: exposure cannot rise without clipping
        // them, so the gamma lifts the middle tones.
        let mut img = ramp(5.0, 110.0, [1.0; 3]);
        for x in 0..6 {
            for y in 0..8 {
                img.put_pixel(x, y, Rgb([255, 255, 255]));
            }
        }
        let before = stats(&img);
        assert_eq!(before.high, 1.0);
        let auto = auto_light(&before);
        within_limits(&auto);
        assert_eq!(auto.tone.exposure, 0.0);
        let after = stats(&with_auto(&img, &auto));
        assert!(after.median > 0.4, "{before:?} -> {after:?}, {auto:?}");
        assert_eq!(after.high, 1.0);
    }

    #[test]
    fn a_well_exposed_neutral_picture_barely_changes() {
        let a = auto_light(&stats(&ramp(0.0, 255.0, [1.0; 3])));
        let t = &a.tone;
        for v in [t.exposure, t.whites, t.blacks] {
            assert!(v.abs() <= 5.0, "{a:?}");
        }
        assert_eq!(t.levels.gamma, 1.0);
        assert_eq!((a.colour.warmth, a.colour.tint), (0.0, 0.0));
    }

    #[test]
    fn black_white_and_flat_pictures_change_nothing() {
        for px in [[0, 0, 0], [255, 255, 255], [118, 118, 118]] {
            let a = auto_light(&stats(&RgbImage::from_pixel(16, 16, Rgb(px))));
            within_limits(&a);
            assert_eq!(a.tone, Tone::NONE, "{px:?}");
            assert_eq!(a.colour, Colour::NONE, "{px:?}");
        }
    }

    #[test]
    fn an_empty_picture_or_bad_numbers_give_finite_values() {
        within_limits(&auto_light(&stats(&RgbImage::new(0, 0))));
        within_limits(&auto_light(&AutoStats {
            low: f64::NAN,
            median: f64::INFINITY,
            high: -1.0,
            mid: [f64::NAN, 2.0, -3.0],
        }));
    }
}
