//! The photo score (docs/05-organising.md, "Photo score").
//!
//! The score is a sum of lines, each worked out from one photo's record in
//! the album index and, for Focus, Subject focus and Size, [`Stats`] over
//! every photo in the index. It is kept in the index
//! ([`crate::index::Derived::score`]); this module only works it out.
//! [`photo_score`] answers the breakdown the score card shows.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::album::Album;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::index::{Kind, Photo};
use crate::text;

/// One line of a score breakdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ScoreLine {
    /// "Focus", "Exposure", ...
    pub label: String,
    /// Why it scored this, e.g. "well exposed".
    pub why: String,
    /// Signed whole points; never 0 (a line worth 0 is left out).
    pub points: i32,
}

/// `photo_score`'s answer: the score card's breakdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ScoreBreakdown {
    /// The sum of the lines. For a photo that is not analysed this is the
    /// sum of the lines it has, though its tile shows "–".
    pub total: i32,
    /// False while the photo has not been read: Focus, Exposure, Clipping,
    /// Colour variety and Composition are then left out.
    pub analysed: bool,
    /// True for an analysed photo read by a scan older than version 5:
    /// Subject focus, Contrast, Noise and Saturation are left out until the
    /// next scan reads it again.
    pub remeasure: bool,
    /// The non-zero lines, in the order of the spec's table.
    pub lines: Vec<ScoreLine>,
}

/// What the score reads from the whole album index, worked out at each
/// rescore (docs/05-organising.md, "Inputs").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stats {
    /// `S`: the sharpness of every analysed photo, sorted ascending.
    pub sharpness: Vec<f32>,
    /// `T`: the subject sharpness of every photo that has it, sorted
    /// ascending.
    pub subject: Vec<f32>,
    /// The album's megapixel range `(lo, hi)`: the 5th and 95th percentile
    /// of every photo that is not a video and has a size. None when there
    /// is none.
    pub size: Option<(f64, f64)>,
}

impl Stats {
    /// The stats of every photo in `photos`.
    pub fn of(photos: &[Photo]) -> Self {
        let mut sharpness = Vec::new();
        let mut subject = Vec::new();
        let mut sizes = Vec::new();
        for p in photos {
            if let Some(a) = p.analysis() {
                sharpness.push(a.sharpness);
                if let Some(m) = a.more() {
                    subject.push(m.subject_sharpness);
                }
            }
            let mp = megapixels(p);
            if p.kind != Kind::Video && mp > 0.0 {
                sizes.push(mp);
            }
        }
        sharpness.sort_unstable_by(f32::total_cmp);
        subject.sort_unstable_by(f32::total_cmp);
        sizes.sort_unstable_by(f64::total_cmp);
        let size = (!sizes.is_empty()).then(|| {
            let last = (sizes.len() - 1) as f64;
            let at = |share: f64| sizes[(last * share).floor() as usize];
            (at(0.05), at(0.95))
        });
        Self {
            sharpness,
            subject,
            size,
        }
    }

    /// The heap bytes the lists hold, by capacity.
    pub fn heap_bytes(&self) -> usize {
        (self.sharpness.capacity() + self.subject.capacity()) * size_of::<f32>()
    }
}

/// Which line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Focus,
    Subject,
    Exposure,
    Clipping,
    Contrast,
    Noise,
    Variety,
    Saturation,
    Composition,
    People,
    Size,
    Burst,
    Star,
    Hidden,
    Nudges,
}

/// `min(1, max(0, x))`.
fn clamp(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

/// Halves away from zero, to a whole number of points.
fn round(x: f64) -> i32 {
    x.round() as i32
}

/// The share of `sorted` strictly below `v`, over `n - 1`; 0.5 when there
/// are at most one value.
pub fn percentile(sorted: &[f32], v: f32) -> f64 {
    let n = sorted.len();
    if n <= 1 {
        return 0.5;
    }
    let below = sorted.partition_point(|&s| s < v);
    // A photo re-read since the list was made may not be in it; it can
    // then be above every value, but its share stays at most 1.
    (below as f64 / (n - 1) as f64).min(1.0)
}

/// Colour variety: the mean distance of the 9 grid colours from their mean
/// colour, over the largest possible RGB distance; 0 with no grid.
pub(crate) fn variety(grid: Option<&[u8; 27]>) -> f64 {
    let Some(grid) = grid else { return 0.0 };
    // An array, not a Vec: the Most interesting sort calls this for every
    // photo, and 100,000 allocations cost a few milliseconds.
    let mut cells = [[0.0_f64; 3]; 9];
    for (cell, c) in cells.iter_mut().zip(grid.as_chunks::<3>().0) {
        *cell = [f64::from(c[0]), f64::from(c[1]), f64::from(c[2])];
    }
    let mut mean = [0.0; 3];
    for c in &cells {
        for i in 0..3 {
            mean[i] += c[i] / 9.0;
        }
    }
    let spread: f64 = cells
        .iter()
        .map(|c| {
            ((c[0] - mean[0]).powi(2) + (c[1] - mean[1]).powi(2) + (c[2] - mean[2]).powi(2)).sqrt()
        })
        .sum::<f64>()
        / 9.0;
    clamp(spread / (3.0 * 255.0_f64 * 255.0).sqrt())
}

fn megapixels(p: &Photo) -> f64 {
    f64::from(p.width) * f64::from(p.height) / 1_000_000.0
}

/// The megapixels that score 0 on the absolute part of the Size line.
const SIZE_FLOOR: f64 = 0.3;
/// The megapixels that score 1 on it.
const SIZE_FULL: f64 = 24.0;

/// `u`, the absolute part of the Size line: 0 at 0.3 MP, 1 at 24 MP, on a
/// log scale.
fn size_absolute(mp: f64) -> f64 {
    clamp((mp / SIZE_FLOOR).log2() / (SIZE_FULL / SIZE_FLOOR).log2())
}

/// `t`, the photo's place in the album's own range on a log scale; None
/// when the album has one size (its range within 5 %), which counts as 1.
fn size_relative(mp: f64, range: Option<(f64, f64)>) -> Option<f64> {
    match range {
        Some((lo, hi)) if hi > lo * 1.05 => Some(clamp((mp / lo).ln() / (hi / lo).ln())),
        _ => None,
    }
}

/// Every line's points, rounded, in table order. Lines that do not apply
/// are left out.
fn raw_lines(p: &Photo, stats: &Stats) -> Vec<(Line, i32)> {
    let mut out = Vec::with_capacity(15);
    if let Some(a) = p.analysis() {
        let more = a.more();
        out.push((
            Line::Focus,
            round(20.0 * percentile(&stats.sharpness, a.sharpness)),
        ));
        if let Some(m) = more {
            out.push((
                Line::Subject,
                round(20.0 * percentile(&stats.subject, m.subject_sharpness)),
            ));
        }
        let luma = f64::from(a.mean_luma);
        out.push((
            Line::Exposure,
            round(20.0 * clamp(1.0 - (luma - 0.48).abs() * 2.2)),
        ));
        let clipped = f64::from(a.clipped_highlights) + f64::from(a.clipped_shadows);
        if clipped > 0.02 {
            out.push((
                Line::Clipping,
                round(-15.0 * clamp((clipped - 0.02) / (0.12 - 0.02))),
            ));
        }
        if let Some(m) = more {
            let range = f64::from(m.tonal_range);
            out.push((
                Line::Contrast,
                round(10.0 * clamp((range - 0.3) / 0.5) - 5.0),
            ));
            let noise = f64::from(m.noise);
            out.push((Line::Noise, round(-10.0 * clamp((noise - 1.5) / 3.5))));
        }
        out.push((
            Line::Variety,
            round(10.0 * clamp(variety(a.colour_grid()) / 0.3)),
        ));
        if let Some(m) = more {
            let sat = f64::from(m.saturation);
            out.push((Line::Saturation, round(5.0 * clamp((sat - 0.1) / 0.3))));
        }
        let d = (f64::from(a.saliency_x) - 0.5).hypot(f64::from(a.saliency_y) - 0.5);
        let big_d = (1.0_f64 / 6.0).hypot(1.0 / 6.0);
        out.push((
            Line::Composition,
            round(5.0 * clamp(1.0 - (d - big_d).abs() / big_d)),
        ));
    }
    out.push((Line::People, (5 * i32::from(p.people)).min(10)));
    let mp = megapixels(p);
    if p.kind != Kind::Video && mp > 0.0 {
        let t = size_relative(mp, stats.size).unwrap_or(1.0);
        out.push((
            Line::Size,
            round(15.0 * (t + size_absolute(mp)) / 2.0 - 5.0),
        ));
    }
    if p.derived.burst.is_some() {
        out.push((Line::Burst, if p.derived.keeper { 5 } else { -10 }));
    }
    if p.star() {
        out.push((Line::Star, 50));
    }
    if p.hidden() {
        out.push((Line::Hidden, -50));
    }
    out.push((Line::Nudges, p.score_adjust));
    out.retain(|(_, points)| *points != 0);
    out
}

/// The score the album index keeps and a tile shows: None while the photo
/// is not analysed ("–").
pub fn score(p: &Photo, stats: &Stats) -> Option<i32> {
    p.analysis()?;
    Some(
        raw_lines(p, stats)
            .iter()
            .fold(0_i32, |sum, (_, n)| sum.saturating_add(*n)),
    )
}

/// The breakdown of `p`'s score, with the "why" of each line.
pub fn breakdown(p: &Photo, stats: &Stats) -> ScoreBreakdown {
    let lines: Vec<ScoreLine> = raw_lines(p, stats)
        .into_iter()
        .map(|(line, points)| ScoreLine {
            label: label(line).to_owned(),
            why: why(line, p, stats),
            points,
        })
        .collect();
    ScoreBreakdown {
        total: lines
            .iter()
            .fold(0_i32, |sum, l| sum.saturating_add(l.points)),
        analysed: p.analysis().is_some(),
        remeasure: p.analysis().is_some_and(|a| a.more().is_none()),
        lines,
    }
}

fn label(line: Line) -> &'static str {
    use text::score as t;
    match line {
        Line::Focus => t::FOCUS,
        Line::Subject => t::SUBJECT,
        Line::Exposure => t::EXPOSURE,
        Line::Clipping => t::CLIPPING,
        Line::Contrast => t::CONTRAST,
        Line::Noise => t::NOISE,
        Line::Variety => t::VARIETY,
        Line::Saturation => t::SATURATION,
        Line::Composition => t::COMPOSITION,
        Line::People => t::PEOPLE,
        Line::Size => t::SIZE,
        Line::Burst => t::BURST,
        Line::Star => t::STAR,
        Line::Hidden => t::HIDDEN,
        Line::Nudges => t::NUDGES,
    }
}

/// A share 0 to 1 as a whole percent.
fn percent(share: f64) -> i64 {
    (share * 100.0).round() as i64
}

fn why(line: Line, p: &Photo, stats: &Stats) -> String {
    use text::score as t;
    let a = p.analysis().copied().unwrap_or_default();
    let more = a.more();
    match line {
        Line::Focus => t::frame_sharper_than(percent(percentile(&stats.sharpness, a.sharpness))),
        Line::Subject => {
            let v = more.map_or(0.0, |m| m.subject_sharpness);
            t::part_sharper_than(percent(percentile(&stats.subject, v)))
        }
        Line::Exposure => {
            if a.mean_luma < 0.3 {
                t::DARK_SIDE.to_owned()
            } else if a.mean_luma > 0.68 {
                t::BRIGHT_SIDE.to_owned()
            } else {
                t::WELL_EXPOSED.to_owned()
            }
        }
        Line::Clipping => {
            let mut parts = Vec::new();
            if a.clipped_highlights > 0.005 {
                parts.push(t::blown(percent(f64::from(a.clipped_highlights))));
            }
            if a.clipped_shadows > 0.005 {
                parts.push(t::crushed(percent(f64::from(a.clipped_shadows))));
            }
            if parts.is_empty() {
                t::CLIPPED.to_owned()
            } else {
                parts.join(", ")
            }
        }
        Line::Contrast => {
            let r = more.map_or(0.0, |m| m.tonal_range);
            if r >= 0.7 {
                t::FULL_RANGE.to_owned()
            } else if r <= 0.4 {
                t::FLAT_RANGE.to_owned()
            } else {
                t::SOME_RANGE.to_owned()
            }
        }
        Line::Noise => {
            if more.is_some_and(|m| m.noise >= 3.0) {
                t::GRAINY.to_owned()
            } else {
                t::LITTLE_GRAIN.to_owned()
            }
        }
        Line::Variety => {
            if variety(a.colour_grid()) >= 0.198 {
                t::MANY_COLOURS.to_owned()
            } else {
                t::SOME_COLOUR.to_owned()
            }
        }
        Line::Saturation => {
            if more.is_some_and(|m| m.saturation >= 0.3) {
                t::VIVID.to_owned()
            } else {
                t::MUTED.to_owned()
            }
        }
        Line::Composition => t::NEAR_A_THIRD.to_owned(),
        Line::People => t::people(p.people),
        Line::Size => {
            let mp = megapixels(p);
            match size_relative(mp, stats.size) {
                Some(r) if r >= 0.75 => t::megapixels_large(mp),
                Some(r) if r <= 0.25 => t::megapixels_small(mp),
                _ => t::megapixels(mp),
            }
        }
        Line::Burst => {
            if p.derived.keeper {
                t::BEST_IN_BURST.to_owned()
            } else {
                t::BETTER_IN_BURST.to_owned()
            }
        }
        Line::Star => t::STARRED.to_owned(),
        Line::Hidden => t::HIDDEN_WHY.to_owned(),
        Line::Nudges => t::nudged(p.score_adjust),
    }
}

/// `photo_score(id)`: the breakdown of one photo's score, from the album
/// index. `photo_not_found` when the photo is not in it (missing, unreadable
/// or outside the open scope).
pub fn photo_score(album: &Album, id: i64) -> AppResult<ScoreBreakdown> {
    let not_found = || AppError::new(ErrorCode::PhotoNotFound, text::photo::NOT_FOUND);
    let id = u32::try_from(id).map_err(|_| not_found())?;
    album
        .index()
        .read(|v| v.get(id).map(|p| breakdown(p, v.stats())))
        .ok_or_else(not_found)
}

#[cfg(test)]
mod tests;
