//! Image analysis (docs/03-media-and-scanning.md, "Image analysis"): the
//! quality measures, perceptual hash and colours stored as a photo's
//! `analysis` JSON. The photo score, bursts and colour sorting (docs/05)
//! read them, so every step is pinned: change one and raise
//! [`super::SCAN_VERSION`].
//!
//! The input is the small thumbnail's pixels before encoding (upright,
//! sRGB, flattened on white, at most 512 px) and, when the source has
//! alpha, its alpha plane at the same size ([`crate::thumbs::make::Buffers`],
//! [`super::pixels::small_alpha`]).

use image::{GrayImage, ImageBuffer, Pixel, RgbImage};
use serde::Serialize;

/// The analysis image fits inside this many pixels a side.
pub const SIDE: u32 = 256;
/// Grey levels at or below this are clipped shadows.
pub const SHADOWS: u8 = 8;
/// Grey levels at or above this are clipped highlights.
pub const HIGHLIGHTS: u8 = 247;
/// The saliency weight's spread, in fractions of the picture.
pub const SALIENCY_SIGMA: f64 = 0.3;
/// Alpha below this is a transparent pixel.
pub const ALPHA_OPAQUE: u8 = 250;
/// `subject_sharpness` looks at this many cells a side.
pub const SUBJECT_CELLS: usize = 4;
/// The side of a `noise` block, in pixels of the 1600 px buffer.
pub const NOISE_BLOCK: usize = 16;

/// The `analysis` JSON, keys in the order docs/03 lists them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Analysis {
    pub sharpness: f64,
    pub mean_luma: f64,
    pub clipped_shadows: f64,
    pub clipped_highlights: f64,
    pub saliency_x: f64,
    pub saliency_y: f64,
    /// 16 hex digits.
    pub dhash: String,
    pub avg_colour: [u8; 3],
    /// 3 × 3 cells, row-major, RGB.
    pub colour_grid: Vec<u8>,
    pub transparent: bool,
    /// The Laplacian variance of the sharpest cell of a 4 × 4 grid.
    pub subject_sharpness: f64,
    /// Noise in flat areas of the 1600 px buffer, in grey levels.
    pub noise: f64,
    /// (99th − 1st percentile grey level) / 255.
    pub tonal_range: f64,
    /// Mean HSV saturation, 0 to 1.
    pub saturation: f64,
}

impl Analysis {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }
}

/// Analyses the small thumbnail's pixels (`small`) and, when the source has
/// alpha, its alpha plane (`alpha`, the same size). `noise` is measured on
/// `small` itself; the scan uses [`analyse_buffers`], which measures it on
/// the 1600 px buffer.
pub fn analyse(small: &RgbImage, alpha: Option<&GrayImage>) -> Analysis {
    analyse_with(small, small, alpha)
}

/// [`analyse`] of the pixels pass's buffers: everything from the small one,
/// except `noise`, from the 1600 px one, where grain is not averaged away.
pub fn analyse_buffers(b: &crate::thumbs::make::Buffers, alpha: Option<&GrayImage>) -> Analysis {
    analyse_with(&b.small, &b.medium, alpha)
}

fn analyse_with(small: &RgbImage, medium: &RgbImage, alpha: Option<&GrayImage>) -> Analysis {
    let (w, h) = crate::thumbs::make::fitted(small.width(), small.height(), SIDE);
    let colour = resized(small, w, h);
    let transparent = alpha.is_some_and(|a| transparent(&resized(a, w, h)));
    let grey = grey_of(&colour);
    let (w, h) = (w as usize, h as usize);
    let n = (w * h) as f64;

    let total: u64 = grey.iter().map(|&p| u64::from(p)).sum();
    let shadows = grey.iter().filter(|&&p| p <= SHADOWS).count();
    let highlights = grey.iter().filter(|&&p| p >= HIGHLIGHTS).count();
    let (saliency_x, saliency_y) = saliency(&grey, w, h);

    let planes: Vec<Vec<u8>> = (0..3)
        .map(|c| colour.pixels().map(|p| p.0[c]).collect())
        .collect();
    let area = (w * h) as u64;
    // A mean as a level: sum / area, rounded half up, in integers.
    let level = |sum: u64| ((2 * sum + area) / (2 * area)).min(255) as u8;
    let avg_colour = [0, 1, 2].map(|c| level(planes[c].iter().map(|&v| u64::from(v)).sum()));
    let cells: Vec<Vec<u64>> = planes.iter().map(|p| box_resize(p, w, h, 3, 3)).collect();
    let colour_grid = (0..9)
        .flat_map(|cell| cells.iter().map(move |plane| level(plane[cell])))
        .collect();

    Analysis {
        sharpness: round(sharpness(&grey, w, h), 2),
        mean_luma: round(total as f64 / 255.0 / n, 3),
        clipped_shadows: round(shadows as f64 / n, 3),
        clipped_highlights: round(highlights as f64 / n, 3),
        saliency_x: round(saliency_x, 3),
        saliency_y: round(saliency_y, 3),
        dhash: dhash(&grey, w, h),
        avg_colour,
        colour_grid,
        transparent,
        subject_sharpness: round(subject_sharpness(&grey, w, h), 2),
        noise: round(
            noise(
                &grey_of(medium),
                medium.width() as usize,
                medium.height() as usize,
            ),
            2,
        ),
        tonal_range: round(tonal_range(&grey), 3),
        saturation: round(saturation(&colour), 3),
    }
}

/// The 4-neighbour Laplacian's variance over the interior pixels inside
/// each cell of a [`SUBJECT_CELLS`]-a-side grid; the largest. 0 when no
/// cell has an interior pixel.
fn subject_sharpness(grey: &[u8], w: usize, h: usize) -> f64 {
    if w < 3 || h < 3 {
        return 0.0;
    }
    let p = |x: usize, y: usize| i64::from(grey[y * w + x]);
    let n = SUBJECT_CELLS;
    let mut best = 0.0_f64;
    for cy in 0..n {
        for cx in 0..n {
            let (x0, x1) = ((cx * w / n).max(1), ((cx + 1) * w / n).min(w - 1));
            let (y0, y1) = ((cy * h / n).max(1), ((cy + 1) * h / n).min(h - 1));
            let (mut sum, mut squares, mut count) = (0i128, 0i128, 0i128);
            for y in y0..y1 {
                for x in x0..x1 {
                    let v = 4 * p(x, y) - p(x - 1, y) - p(x + 1, y) - p(x, y - 1) - p(x, y + 1);
                    sum += i128::from(v);
                    squares += i128::from(v * v);
                    count += 1;
                }
            }
            if count > 0 {
                best = best.max((count * squares - sum * sum) as f64 / (count * count) as f64);
            }
        }
    }
    best
}

/// Noise in flat areas: Immerkær's estimate (the 3 × 3 mask
/// `[1 −2 1; −2 4 −2; 1 −2 1]`, σ = √(π/2) · Σ|r| / (6 · count)) over the
/// interior of each whole [`NOISE_BLOCK`]-pixel block with no clipped
/// pixel, then over the flattest tenth of those blocks (at least one). 0
/// when no block qualifies.
fn noise(grey: &[u8], w: usize, h: usize) -> f64 {
    let b = NOISE_BLOCK;
    let p = |x: usize, y: usize| i64::from(grey[y * w + x]);
    let mut blocks: Vec<u64> = Vec::with_capacity((w / b) * (h / b));
    for by in 0..h / b {
        'block: for bx in 0..w / b {
            let (x0, y0) = (bx * b, by * b);
            for y in y0..y0 + b {
                for &v in &grey[y * w + x0..y * w + x0 + b] {
                    if v <= SHADOWS || v >= HIGHLIGHTS {
                        continue 'block;
                    }
                }
            }
            let mut activity = 0u64;
            for y in y0 + 1..y0 + b - 1 {
                for x in x0 + 1..x0 + b - 1 {
                    let r = p(x - 1, y - 1) - 2 * p(x, y - 1) + p(x + 1, y - 1) - 2 * p(x - 1, y)
                        + 4 * p(x, y)
                        - 2 * p(x + 1, y)
                        + p(x - 1, y + 1)
                        - 2 * p(x, y + 1)
                        + p(x + 1, y + 1);
                    activity += r.unsigned_abs();
                }
            }
            blocks.push(activity);
        }
    }
    if blocks.is_empty() {
        return 0.0;
    }
    blocks.sort_unstable();
    let k = (blocks.len() / 10).max(1);
    let total: u64 = blocks[..k].iter().sum();
    let count = (k * (b - 2) * (b - 2)) as f64;
    (std::f64::consts::PI / 2.0).sqrt() * total as f64 / (6.0 * count)
}

/// (99th − 1st percentile grey level) / 255: the percentile level is the
/// lowest whose running count reaches that share of the pixels.
fn tonal_range(grey: &[u8]) -> f64 {
    if grey.is_empty() {
        return 0.0;
    }
    let mut hist = [0u64; 256];
    for &v in grey {
        hist[usize::from(v)] += 1;
    }
    let n = grey.len() as u64;
    // The level where the running count first reaches `per_100 · n / 100`.
    let level = |per_100: u64| {
        let need = (per_100 * n).div_ceil(100).max(1);
        let mut seen = 0;
        for (level, &c) in hist.iter().enumerate() {
            seen += c;
            if seen >= need {
                return level;
            }
        }
        255
    };
    (level(99) - level(1)) as f64 / 255.0
}

/// The mean over the pixels of `(max − min) / max` of R, G and B; 0 for a
/// black pixel.
fn saturation(img: &RgbImage) -> f64 {
    let n = u64::from(img.width()) * u64::from(img.height());
    if n == 0 {
        return 0.0;
    }
    let sum: f64 = img
        .pixels()
        .map(|p| {
            let [r, g, b] = p.0;
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            if max == 0 {
                0.0
            } else {
                f64::from(max - min) / f64::from(max)
            }
        })
        .sum();
    sum / n as f64
}

/// `img` resized to `w × h` with Lanczos3; unchanged when it is that size.
fn resized<P>(img: &ImageBuffer<P, Vec<u8>>, w: u32, h: u32) -> ImageBuffer<P, Vec<u8>>
where
    P: Pixel<Subpixel = u8> + 'static,
{
    if img.dimensions() == (w, h) {
        img.clone()
    } else {
        crate::thumbs::make::lanczos(img, w, h)
    }
}

/// `round(0.299·R + 0.587·G + 0.114·B)`, worked in integers so no
/// floating-point error can move a level.
fn grey_of(img: &RgbImage) -> Vec<u8> {
    img.pixels()
        .map(|p| {
            let [r, g, b] = p.0.map(u32::from);
            ((299 * r + 587 * g + 114 * b + 500) / 1000) as u8
        })
        .collect()
}

/// `x` rounded to `decimals`, with no negative zero.
fn round(x: f64, decimals: i32) -> f64 {
    let scale = 10f64.powi(decimals);
    let r = (x * scale).round() / scale;
    if r == 0.0 { 0.0 } else { r }
}

/// The variance of the 4-neighbour Laplacian over the interior pixels,
/// summed in integers.
fn sharpness(grey: &[u8], w: usize, h: usize) -> f64 {
    if w < 3 || h < 3 {
        return 0.0;
    }
    let p = |x: usize, y: usize| i64::from(grey[y * w + x]);
    let (mut sum, mut squares) = (0i128, 0i128);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let v = 4 * p(x, y) - p(x - 1, y) - p(x + 1, y) - p(x, y - 1) - p(x, y + 1);
            sum += i128::from(v);
            squares += i128::from(v * v);
        }
    }
    let n = ((w - 2) * (h - 2)) as i128;
    // mean(v²) − mean(v)² = (n·Σv² − (Σv)²) / n²
    (n * squares - sum * sum) as f64 / (n * n) as f64
}

/// The gradient-weighted centre of the picture, pulled toward the middle by
/// a Gaussian of σ = 0.3. (0.5, 0.5) when nothing has a gradient.
fn saliency(grey: &[u8], w: usize, h: usize) -> (f64, f64) {
    if w < 3 || h < 3 {
        return (0.5, 0.5);
    }
    let p = |x: usize, y: usize| i64::from(grey[y * w + x]);
    let (wf, hf) = (w as f64, h as f64);
    let two_sigma_sq = 2.0 * SALIENCY_SIGMA * SALIENCY_SIGMA;
    let (mut sum, mut sum_x, mut sum_y) = (0.0, 0.0, 0.0);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let g = (p(x + 1, y) - p(x - 1, y)).abs() + (p(x, y + 1) - p(x, y - 1)).abs();
            if g == 0 {
                continue;
            }
            let (fx, fy) = (x as f64 / wf, y as f64 / hf);
            let (nx, ny) = (fx - 0.5, fy - 0.5);
            let e = (g * g) as f64 * (-(nx * nx + ny * ny) / two_sigma_sq).exp();
            sum += e;
            sum_x += e * fx;
            sum_y += e * fy;
        }
    }
    if sum == 0.0 {
        (0.5, 0.5)
    } else {
        (sum_x / sum, sum_y / sum)
    }
}

/// The 9 × 8 difference hash: one bit per neighbour pair, 1 when the right
/// one is brighter; rows top to bottom, most significant bit first. The
/// box-filtered means are compared exactly, unrounded.
fn dhash(grey: &[u8], w: usize, h: usize) -> String {
    let small = box_resize(grey, w, h, 9, 8);
    let mut bits = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            bits <<= 1;
            if small[y * 9 + x] < small[y * 9 + x + 1] {
                bits |= 1;
            }
        }
    }
    format!("{bits:016x}")
}

/// More than 0.5% of the pixels have alpha below 250.
fn transparent(alpha: &GrayImage) -> bool {
    let n = alpha.pixels().filter(|p| p.0[0] < ALPHA_OPAQUE).count() as u64;
    n * 200 > u64::from(alpha.width()) * u64::from(alpha.height())
}

/// For each output index along one side, the source indices it covers and
/// by how much, for an area average from `src` pixels to `dst`. Positions
/// are counted in `1/dst` of a source pixel, so every weight is an integer
/// and the weights of one output add up to `src`. Enlarging works too: an
/// output inside one source pixel takes it whole.
fn box_weights(src: usize, dst: usize) -> Vec<Vec<(usize, u64)>> {
    (0..dst)
        .map(|o| {
            let (lo, hi) = (o * src, (o + 1) * src);
            (lo / dst..hi.div_ceil(dst).min(src))
                .filter_map(|i| {
                    let cover = hi.min((i + 1) * dst) - lo.max(i * dst);
                    (cover > 0).then_some((i, cover as u64))
                })
                .collect()
        })
        .collect()
}

/// One `w × h` plane resized to `dw × dh` by area average (a box filter).
/// Each output is its area's weighted sum; every output's weights add up to
/// `w · h`, so the sums compare exactly and the mean is `sum / (w · h)`.
fn box_resize(plane: &[u8], w: usize, h: usize, dw: usize, dh: usize) -> Vec<u64> {
    let (wx, wy) = (box_weights(w, dw), box_weights(h, dh));
    let mut out = Vec::with_capacity(dw * dh);
    for row in &wy {
        for col in &wx {
            let mut sum = 0u64;
            for &(y, fy) in row {
                for &(x, fx) in col {
                    sum += u64::from(plane[y * w + x]) * fx * fy;
                }
            }
            out.push(sum);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use image::{Luma, Rgb};

    use super::*;

    fn flat(w: u32, h: u32, v: u8) -> RgbImage {
        RgbImage::from_pixel(w, h, Rgb([v, v, v]))
    }

    fn grey_image(w: u32, h: u32, mut f: impl FnMut(u32, u32) -> u8) -> RgbImage {
        RgbImage::from_fn(w, h, |x, y| {
            let v = f(x, y);
            Rgb([v, v, v])
        })
    }

    #[test]
    fn flat_grey() {
        let a = analyse(&flat(64, 48, 128), None);
        assert_eq!(a.sharpness, 0.0);
        assert_eq!((a.saliency_x, a.saliency_y), (0.5, 0.5));
        assert_eq!(a.mean_luma, 0.502);
        assert_eq!((a.clipped_shadows, a.clipped_highlights), (0.0, 0.0));
        assert_eq!(a.dhash, "0000000000000000");
        assert_eq!(a.avg_colour, [128, 128, 128]);
        assert_eq!(a.colour_grid, vec![128; 27]);
        assert!(!a.transparent);
    }

    #[test]
    fn flat_pictures_of_any_size_hash_to_zero() {
        // Box means of one level must compare equal, whatever the areas.
        for (w, h, v) in [(256, 171, 255), (64, 48, 100), (100, 7, 3), (13, 250, 201)] {
            let a = analyse(&flat(w, h, v), None);
            assert_eq!(a.dhash, "0000000000000000", "{w} x {h} of {v}");
            assert_eq!(a.colour_grid, vec![v; 27], "{w} x {h} of {v}");
            assert_eq!(a.avg_colour, [v; 3]);
        }
    }

    #[test]
    fn black_and_white_clip() {
        let a = analyse(&flat(40, 30, 0), None);
        assert_eq!(
            (a.mean_luma, a.clipped_shadows, a.clipped_highlights),
            (0.0, 1.0, 0.0)
        );
        let a = analyse(&flat(40, 30, 255), None);
        assert_eq!(
            (a.mean_luma, a.clipped_shadows, a.clipped_highlights),
            (1.0, 0.0, 1.0)
        );
        // The thresholds are inclusive.
        assert_eq!(analyse(&flat(4, 4, 8), None).clipped_shadows, 1.0);
        assert_eq!(analyse(&flat(4, 4, 9), None).clipped_shadows, 0.0);
        assert_eq!(analyse(&flat(4, 4, 247), None).clipped_highlights, 1.0);
        assert_eq!(analyse(&flat(4, 4, 246), None).clipped_highlights, 0.0);
        // A quarter black: 0.25.
        let a = analyse(
            &grey_image(8, 8, |x, y| if x < 4 && y < 4 { 0 } else { 128 }),
            None,
        );
        assert_eq!(a.clipped_shadows, 0.25);
    }

    #[test]
    fn grey_is_the_rounded_luma_of_srgb_values() {
        // 0.299·200 + 0.587·100 + 0.114·50 = 124.2 → 124.
        let img = RgbImage::from_pixel(2, 2, Rgb([200, 100, 50]));
        assert_eq!(analyse(&img, None).mean_luma, 0.486); // 124 / 255
        // 0.299·255 = 76.245 → 76; 0.587·255 = 149.685 → 150.
        let red = RgbImage::from_pixel(2, 2, Rgb([255, 0, 0]));
        assert_eq!(analyse(&red, None).mean_luma, 0.298);
        let green = RgbImage::from_pixel(2, 2, Rgb([0, 255, 0]));
        assert_eq!(analyse(&green, None).mean_luma, 0.588);
    }

    #[test]
    fn sharpness_is_the_laplacian_variance() {
        // 4 × 3: interior pixels (1,1) and (2,1). p(1,1) = 10, the rest 0:
        // v = 40 and −10; mean 15, mean of squares 850, variance 625.
        let img = grey_image(4, 3, |x, y| if (x, y) == (1, 1) { 10 } else { 0 });
        assert_eq!(analyse(&img, None).sharpness, 625.0);
        // No interior pixels: 0.
        assert_eq!(
            analyse(&grey_image(2, 5, |x, _| x as u8 * 200), None).sharpness,
            0.0
        );
        assert_eq!(analyse(&grey_image(1, 1, |_, _| 7), None).sharpness, 0.0);
        // A sharp edge measures higher than the same edge blurred.
        let sharp = grey_image(64, 64, |x, _| if x < 32 { 0 } else { 255 });
        let soft = grey_image(64, 64, |x, _| (x * 4).min(255) as u8);
        assert!(analyse(&sharp, None).sharpness > analyse(&soft, None).sharpness);
    }

    #[test]
    fn an_off_centre_bright_spot_pulls_the_saliency_point() {
        let img = grey_image(64, 64, |x, y| if (x, y) == (48, 16) { 255 } else { 0 });
        let a = analyse(&img, None);
        assert!((a.saliency_x - 0.75).abs() < 0.005, "{}", a.saliency_x);
        assert!((a.saliency_y - 0.25).abs() < 0.005, "{}", a.saliency_y);
        // Mirrored, it moves the other way.
        let img = grey_image(64, 64, |x, y| if (x, y) == (16, 48) { 255 } else { 0 });
        let b = analyse(&img, None);
        assert!(b.saliency_x < 0.3 && b.saliency_y > 0.7, "{b:?}");
    }

    #[test]
    fn dhash_of_ramps_and_bit_order() {
        // Brighter to the right: every bit is 1.
        let right = grey_image(90, 80, |x, _| (x * 2) as u8);
        assert_eq!(analyse(&right, None).dhash, "ffffffffffffffff");
        // Darker to the right, or only changing downwards: every bit 0.
        let left = grey_image(90, 80, |x, _| 200 - (x * 2) as u8);
        assert_eq!(analyse(&left, None).dhash, "0000000000000000");
        let down = grey_image(90, 80, |_, y| (y * 3) as u8);
        assert_eq!(analyse(&down, None).dhash, "0000000000000000");
        // Rows top to bottom, most significant bit first: only the top row
        // rises.
        let top = grey_image(9, 8, |x, y| if y == 0 { (x * 20) as u8 } else { 50 });
        assert_eq!(analyse(&top, None).dhash, "ff00000000000000");
        // Only the last pair of the bottom row rises.
        let last = grey_image(9, 8, |x, y| if (x, y) == (8, 7) { 99 } else { 50 });
        assert_eq!(analyse(&last, None).dhash, "0000000000000001");
        // In the first pair of the first row: the top bit.
        let first = grey_image(9, 8, |x, y| if (x, y) == (1, 0) { 99 } else { 50 });
        assert_eq!(analyse(&first, None).dhash, "8000000000000000");
    }

    #[test]
    fn the_box_filter_averages_areas() {
        // 18 × 16 to 9 × 8: each cell is the mean of a 2 × 2 block, and the
        // blocks rise to the right.
        let img = grey_image(18, 16, |x, _| (x / 2 * 10 + x % 2) as u8);
        assert_eq!(analyse(&img, None).dhash, "ffffffffffffffff");
    }

    #[test]
    fn average_colour_and_colour_grid() {
        // A 3 × 3 picture is its own grid.
        let cells: Vec<[u8; 3]> = (0..9u8).map(|i| [i * 20, 255 - i * 20, i * 7]).collect();
        let img = RgbImage::from_fn(3, 3, |x, y| Rgb(cells[(y * 3 + x) as usize]));
        let a = analyse(&img, None);
        assert_eq!(a.colour_grid, cells.concat());
        assert_eq!(a.avg_colour, [80, 175, 28]);
        // 6 × 6: each cell averages a 2 × 2 block; 0 and 255 give 127.5,
        // which rounds to 128.
        let img = RgbImage::from_fn(6, 6, |x, _| {
            Rgb(if x % 2 == 0 {
                [0, 0, 0]
            } else {
                [255, 255, 255]
            })
        });
        let a = analyse(&img, None);
        assert_eq!(a.colour_grid, vec![128; 27]);
        assert_eq!(a.avg_colour, [128, 128, 128]);
        // 4 × 2 to 3 × 3: areas split across source pixels.
        let img = RgbImage::from_fn(4, 2, |x, _| Rgb([if x < 2 { 0 } else { 240 }, 0, 0]));
        let a = analyse(&img, None);
        let reds: Vec<u8> = a.colour_grid.chunks(3).map(|c| c[0]).collect();
        // Column 0 covers x 0..1.33 (all 0); column 1 covers 1.33..2.67
        // (half 0, half 240); column 2 covers 2.67..4 (all 240).
        assert_eq!(reds, vec![0, 120, 240, 0, 120, 240, 0, 120, 240]);
    }

    fn alpha_with(transparent: usize) -> GrayImage {
        let mut n = 0;
        GrayImage::from_fn(100, 100, |_, _| {
            n += 1;
            Luma([if n <= transparent { 0 } else { 255 }])
        })
    }

    #[test]
    fn transparency_counts_pixels_with_alpha_below_250() {
        let img = flat(100, 100, 255);
        assert!(analyse(&img, Some(&alpha_with(100))).transparent, "1%");
        assert!(!analyse(&img, Some(&alpha_with(10))).transparent, "0.1%");
        // More than w·h / 200: exactly 0.5% is not.
        assert!(!analyse(&img, Some(&alpha_with(50))).transparent);
        assert!(analyse(&img, Some(&alpha_with(51))).transparent);
        // 249 is transparent, 250 is not.
        let a249 = GrayImage::from_pixel(10, 10, Luma([249]));
        let a250 = GrayImage::from_pixel(10, 10, Luma([250]));
        assert!(analyse(&flat(10, 10, 1), Some(&a249)).transparent);
        assert!(!analyse(&flat(10, 10, 1), Some(&a250)).transparent);
        assert!(!analyse(&img, None).transparent, "no alpha channel");
    }

    #[test]
    fn the_analysis_image_fits_inside_256() {
        // A 512 × 256 small thumbnail becomes 256 × 128. A half-black,
        // half-white split stays a half split.
        let img = grey_image(512, 256, |x, _| if x < 256 { 0 } else { 255 });
        let a = analyse(&img, None);
        assert!((a.mean_luma - 0.5).abs() < 0.01, "{}", a.mean_luma);
        assert_eq!(a.dhash.len(), 16);
        // A one-pixel-high strip keeps at least one pixel.
        let strip = grey_image(512, 1, |x, _| (x / 2) as u8);
        let a = analyse(&strip, None);
        assert_eq!(a.sharpness, 0.0);
        assert_eq!(a.dhash, "ffffffffffffffff");
    }

    #[test]
    fn the_json_has_every_key_in_order_and_is_stable() {
        let img = grey_image(50, 40, |x, y| ((x * 5) ^ (y * 3)) as u8);
        let a = analyse(&img, None).to_json();
        assert_eq!(a, analyse(&img, None).to_json());
        let v: serde_json::Value = serde_json::from_str(&a).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        let mut sorted = vec![
            "avg_colour",
            "clipped_highlights",
            "clipped_shadows",
            "colour_grid",
            "dhash",
            "mean_luma",
            "saliency_x",
            "saliency_y",
            "noise",
            "saturation",
            "sharpness",
            "subject_sharpness",
            "tonal_range",
            "transparent",
        ];
        sorted.sort_unstable();
        assert_eq!(keys, sorted);
        assert!(a.starts_with(r#"{"sharpness":"#), "{a}");
        assert!(a.ends_with(r#""saturation":0.0}"#), "{a}");
        assert_eq!(v["colour_grid"].as_array().unwrap().len(), 27);
        // Rounded: 3 decimals for shares, 2 for sharpness.
        for k in ["mean_luma", "clipped_shadows", "saliency_x"] {
            let x = v[k].as_f64().unwrap();
            assert_eq!((x * 1000.0).round() / 1000.0, x, "{k}");
        }
        let s = v["sharpness"].as_f64().unwrap();
        assert_eq!((s * 100.0).round() / 100.0, s);
    }

    /// A grey level from a fixed xorshift sequence, `128 ± amp`.
    fn noisy(amp: i32) -> impl FnMut() -> u8 {
        let mut state = 0x2545_f491_u32;
        move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let off = (state % (2 * amp as u32 + 1)) as i32 - amp;
            (128 + off) as u8
        }
    }

    #[test]
    fn subject_sharpness_finds_a_sharp_corner_on_a_soft_frame() {
        // A sharp checker patch in the top-left sixteenth, flat elsewhere.
        let img = grey_image(128, 128, |x, y| {
            if x < 32 && y < 32 && (x + y) % 2 == 0 {
                200
            } else {
                100
            }
        });
        let a = analyse(&img, None);
        assert!(a.subject_sharpness > 4.0 * a.sharpness, "{a:?}");
        // Flat: nothing sharp anywhere.
        assert_eq!(analyse(&flat(64, 64, 90), None).subject_sharpness, 0.0);
        // Sharp all over: the sharpest cell is about the whole frame.
        let all = grey_image(128, 128, |x, y| if (x + y) % 2 == 0 { 200 } else { 100 });
        let a = analyse(&all, None);
        assert!(
            (a.subject_sharpness - a.sharpness).abs() < 0.05 * a.sharpness,
            "{a:?}"
        );
    }

    #[test]
    fn noise_grows_with_grain_in_flat_areas() {
        assert_eq!(analyse(&flat(256, 256, 128), None).noise, 0.0);
        let grain = |amp: i32| {
            let mut next = noisy(amp);
            let img = grey_image(256, 256, |_, _| next());
            analyse(&img, None).noise
        };
        let (low, high) = (grain(4), grain(20));
        // Uniform noise of ±a has σ = a / √3: 11.5 for ±20.
        assert!(low > 0.5 && low < high, "{low} {high}");
        assert!(high > 7.0 && high < 14.0, "{high}");
        // Sharp texture next to a clean flat area reads as clean: the
        // flattest blocks decide.
        let img = grey_image(256, 256, |x, y| {
            if x < 128 && (x + y) % 2 == 0 {
                220
            } else {
                120
            }
        });
        assert_eq!(analyse(&img, None).noise, 0.0);
        // Clipped blocks are skipped: noisy white is no evidence.
        let mut next = noisy(20);
        let img = grey_image(64, 64, |_, _| next().saturating_add(120));
        assert_eq!(analyse(&img, None).noise, 0.0);
    }

    #[test]
    fn the_buffers_measure_noise_on_the_1600_buffer() {
        let mut next = noisy(20);
        let medium = grey_image(256, 256, |_, _| next());
        let small = flat(64, 64, 128);
        let b = crate::thumbs::make::Buffers { medium, small };
        let a = analyse_buffers(&b, None);
        assert!(a.noise > 7.0, "{a:?}");
        assert_eq!(a.sharpness, 0.0, "the rest is from the small buffer");
    }

    #[test]
    fn tonal_range_spans_the_1st_to_99th_percentile() {
        assert_eq!(analyse(&flat(40, 40, 99), None).tonal_range, 0.0);
        let split = grey_image(40, 40, |x, _| if x < 20 { 0 } else { 255 });
        assert_eq!(analyse(&split, None).tonal_range, 1.0);
        // A ramp over 64..=191: about half the range.
        let ramp = grey_image(128, 8, |x, _| (64 + x) as u8);
        let r = analyse(&ramp, None).tonal_range;
        assert!((r - 0.49).abs() < 0.02, "{r}");
        // One stray white pixel in 1600 is not the range.
        let speck = grey_image(40, 40, |x, y| if (x, y) == (3, 3) { 255 } else { 80 });
        assert_eq!(analyse(&speck, None).tonal_range, 0.0);
    }

    #[test]
    fn saturation_is_the_mean_hsv_saturation() {
        assert_eq!(analyse(&flat(8, 8, 128), None).saturation, 0.0);
        assert_eq!(analyse(&flat(8, 8, 0), None).saturation, 0.0);
        let red = RgbImage::from_pixel(8, 8, Rgb([255, 0, 0]));
        assert_eq!(analyse(&red, None).saturation, 1.0);
        let pink = RgbImage::from_pixel(8, 8, Rgb([200, 100, 100]));
        assert_eq!(analyse(&pink, None).saturation, 0.5);
    }
}
