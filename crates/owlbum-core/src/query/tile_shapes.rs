//! `query_shapes`: the shape of every tile of a result, so the page can lay
//! out its justified rows before any row arrives (docs/04-browsing.md,
//! "Layout maths"; docs/05-organising.md, "Commands and events").
//!
//! A result can hold hundreds of thousands of tiles, so the answer is
//! compact: the distinct shapes once each, most used first, and the tiles
//! as indexes into that list, written as text with runs folded.
//!
//! The `runs` text is read left to right:
//!
//! - A tile is a palette index written in base 32 with the digits of
//!   [`DIGITS`]: each digit but the last is `DIGITS[32 + d]` (the 32
//!   characters after the first 32), the last is `DIGITS[d]`. An index under
//!   32 is one character.
//! - `.` then a number written the same way, `n`: the tile before it again,
//!   `n` more times.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The digit characters: the first 32 end a number, the next 32 go on.
pub const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// A run is folded when the tile repeats at least this many more times.
const FOLD_FROM: usize = 3;

/// Shapes are kept to this many places, so near-equal sizes share an entry.
const PLACES: f64 = 10_000.0;

/// The answer of `query_shapes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct TileShapes {
    /// The distinct shapes, width / height upright, most used first; 1 for
    /// a photo whose size is not known yet.
    pub palette: Vec<f64>,
    /// The tiles in result order as indexes into `palette` (see the
    /// module's notes for the encoding).
    pub runs: String,
}

/// A photo's shape: width / height, 1 when either is not known.
pub fn shape_of(width: u32, height: u32) -> f64 {
    if width > 0 && height > 0 {
        f64::from(width) / f64::from(height)
    } else {
        1.0
    }
}

fn key(shape: f64) -> u64 {
    // Shapes are positive and finite; rounding keeps the key exact.
    (shape * PLACES).round().max(1.0) as u64
}

/// Writes `n` in the digits of [`DIGITS`].
fn number(out: &mut String, mut n: usize) {
    let mut digits = [0u8; 13];
    let mut len = 0;
    loop {
        digits[len] = (n % 32) as u8;
        len += 1;
        n /= 32;
        if n == 0 {
            break;
        }
    }
    for (i, &d) in digits[..len].iter().rev().enumerate() {
        let go_on = i + 1 < len;
        out.push(char::from(
            DIGITS[usize::from(d) + if go_on { 32 } else { 0 }],
        ));
    }
}

/// Encodes the shapes of the tiles in order.
pub fn encode(shapes: impl IntoIterator<Item = f64>) -> TileShapes {
    use std::collections::HashMap;
    let keys: Vec<u64> = shapes.into_iter().map(key).collect();
    let mut uses: HashMap<u64, usize> = HashMap::new();
    for &k in &keys {
        *uses.entry(k).or_default() += 1;
    }
    let mut order: Vec<(u64, usize)> = uses.into_iter().collect();
    order.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let index: HashMap<u64, usize> = order
        .iter()
        .enumerate()
        .map(|(i, &(k, _))| (k, i))
        .collect();
    let palette = order.iter().map(|&(k, _)| k as f64 / PLACES).collect();

    let mut runs = String::with_capacity(keys.len() / 2);
    let mut i = 0;
    while i < keys.len() {
        let k = keys[i];
        let mut end = i + 1;
        while end < keys.len() && keys[end] == k {
            end += 1;
        }
        let at = index[&k];
        number(&mut runs, at);
        let more = end - i - 1;
        if more >= FOLD_FROM {
            runs.push('.');
            number(&mut runs, more);
        } else {
            for _ in 0..more {
                number(&mut runs, at);
            }
        }
        i = end;
    }
    TileShapes { palette, runs }
}

/// Reads [`TileShapes`] back into one shape per tile (the page does the
/// same in `ui/src/features/grid/shapes.ts`).
pub fn decode(shapes: &TileShapes) -> Vec<f64> {
    let digit = |c: u8| DIGITS.iter().position(|&d| d == c).unwrap_or(0);
    let bytes = shapes.runs.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let read = |i: &mut usize| {
        let mut n = 0usize;
        while *i < bytes.len() {
            let d = digit(bytes[*i]);
            *i += 1;
            n = n * 32 + (d % 32);
            if d < 32 {
                break;
            }
        }
        n
    };
    while i < bytes.len() {
        if bytes[i] == b'.' {
            i += 1;
            let n = read(&mut i);
            let last = out.last().copied().unwrap_or(1.0);
            out.extend(std::iter::repeat_n(last, n));
        } else {
            let at = read(&mut i);
            out.push(shapes.palette.get(at).copied().unwrap_or(1.0));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_in_order_with_runs_folded() {
        let shapes = [1.5, 1.5, 1.5, 1.5, 1.5, 0.75, 1.0, 1.5, 0.75, 0.75];
        let t = encode(shapes);
        assert_eq!(t.palette, vec![1.5, 0.75, 1.0], "most used first");
        assert_eq!(t.runs, "A.EBCABB");
        assert_eq!(decode(&t), shapes.to_vec());
    }

    #[test]
    fn a_long_palette_takes_more_digits() {
        let shapes: Vec<f64> = (1..=2000).map(|i| f64::from(i) / 500.0).collect();
        let t = encode(shapes.iter().copied());
        assert_eq!(t.palette.len(), 2000);
        let back = decode(&t);
        assert_eq!(back.len(), 2000);
        for (a, b) in back.iter().zip(&shapes) {
            assert!((a - b).abs() < 1e-4);
        }
    }

    #[test]
    fn an_unknown_size_is_shape_1() {
        assert!((shape_of(0, 300) - 1.0).abs() < f64::EPSILON);
        assert!((shape_of(400, 0) - 1.0).abs() < f64::EPSILON);
        assert!((shape_of(400, 200) - 2.0).abs() < f64::EPSILON);
    }

    /// A deterministic mix like a real album's: the usual camera and phone
    /// shapes in both orientations, in runs of 1 to 8 as a shoot gives
    /// them, with an odd crop or panorama now and then.
    fn mix(n: usize) -> Vec<f64> {
        let common = [1.5, 2.0 / 3.0, 4.0 / 3.0, 0.75, 16.0 / 9.0, 9.0 / 16.0, 1.0];
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut out = Vec::with_capacity(n);
        while out.len() < n {
            let r = next();
            let shape = if r % 50 == 0 {
                // An odd crop or panorama: its own shape.
                0.3 + (next() % 4000) as f64 / 1000.0
            } else {
                common[(r % common.len() as u64) as usize]
            };
            let run = 1 + (next() % 8) as usize;
            out.extend(std::iter::repeat_n(shape, run.min(n - out.len())));
        }
        out
    }

    #[test]
    fn three_hundred_thousand_tiles_stay_small() {
        let shapes = mix(300_000);
        let t = encode(shapes.iter().copied());
        let size = serde_json::to_string(&t).unwrap().len();
        assert!(size < 200_000, "a real mix is {size} bytes");
        assert_eq!(decode(&t).len(), 300_000);

        // The worst case, no two tiles alike in a row, is a byte a tile.
        let worst: Vec<f64> = (0..300_000)
            .map(|i| if i % 2 == 0 { 1.5 } else { 0.75 })
            .collect();
        let size = serde_json::to_string(&encode(worst)).unwrap().len();
        assert!(size <= 300_100, "alternating shapes are {size} bytes");
    }
}
