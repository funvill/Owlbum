//! The second look (docs/07-tagging.md, "The second look"; issue 359). The
//! object detectors know 80 names, so anything else gets the nearest of
//! them: a crocodile is an elephant and a sheep. A CLIP model, when one is
//! on this computer, looks at each box again with the 400 names of
//! `objects.txt`. Pure functions; [`super::onnx`] runs the model.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use image::{Rgb, RgbImage};

use super::results::{Described, ObjectCount};
use crate::regions::{Found, Kind, Rect};

const LIST: &str = include_str!("objects.txt");
/// How many names at the start of the list are the detectors' own.
const DETECTORS: usize = 80;
/// Detectors find people well, and what they wear or hold fills the box.
const PERSON: &str = "person";
/// Part of a tagger's options hash: raise it when the list or the rules
/// change, and the objects are found again.
pub const VERSION: &str = "look1";
/// At most this many boxes of a photo are looked at, the surest first.
pub const MAX_BOXES: usize = 40;
/// A piece with a longest side under this many pixels says too little.
const SMALLEST: u32 = 64;
/// How much larger than the box's longest side the piece is.
const AROUND: f64 = 1.1;
/// What is round a piece that is not square: CLIP's mean colour.
const GREY: Rgb<u8> = Rgb([122, 116, 104]);
/// CLIP's own scale from cosines to shares.
const SCALE: f32 = 100.0;
/// The share of the new name that takes the place of the detector's.
const SURE: f32 = 0.5;
/// The same for a detector that was itself at least [`FIRM`] sure.
const VERY_SURE: f32 = 0.7;
const FIRM: f32 = 0.9;
/// A box the detector was less sure of than this goes, when at least
/// [`FAR`] other names fit it better than the detector's.
const DOUBTFUL: f32 = 0.7;
const FAR: usize = 40;
/// Two boxes that share this much are one thing: with one name, with two.
const SAME: f64 = 0.7;
const SAME_PLACE: f64 = 0.85;

struct List {
    labels: Vec<&'static str>,
    prompts: Vec<String>,
}

static NAMES: LazyLock<List> = LazyLock::new(|| {
    let (labels, prompts) = LIST
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (label, words) = l.split_once('\t').unwrap_or((l, l));
            let a = if words.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            };
            (label, format!("{a} {words}."))
        })
        .unzip();
    List { labels, prompts }
});

/// The list as CLIP is asked for it: "a photo of " goes before each.
pub fn prompts() -> &'static [String] {
    &NAMES.prompts
}

/// Whether a box is looked at: its name is one of the general detectors'.
/// A detector made for something else knows its own names better.
pub fn looks_at(found: &Found) -> bool {
    found.kind == Kind::Object
        && found.label != PERSON
        && NAMES.labels[..DETECTORS].contains(&found.label.as_str())
}

/// The square piece of the picture around a box; None when it is too small.
pub fn piece(rgb: &RgbImage, at: Rect) -> Option<RgbImage> {
    let (w, h) = (f64::from(rgb.width()), f64::from(rgb.height()));
    let half = (at.w * w).max(at.h * h) * AROUND / 2.0;
    let (cx, cy) = ((at.x + at.w / 2.0) * w, (at.y + at.h / 2.0) * h);
    let x0 = (cx - half).max(0.0) as u32;
    let y0 = (cy - half).max(0.0) as u32;
    let x1 = (cx + half).min(w) as u32;
    let y1 = (cy + half).min(h) as u32;
    let (pw, ph) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    let side = pw.max(ph);
    if side < SMALLEST {
        return None;
    }
    let part = image::imageops::crop_imm(rgb, x0, y0, pw, ph);
    let mut out = RgbImage::from_pixel(side, side, GREY);
    let (dx, dy) = ((side - pw) / 2, (side - ph) / 2);
    image::imageops::replace(&mut out, &*part, i64::from(dx), i64::from(dy));
    Some(out)
}

/// What the second look says of one box.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// The detector's name stays.
    Keep,
    /// It is this, with this share.
    Rename(&'static str, f32),
    /// Nothing like what the detector said, which was not sure itself.
    Drop,
}

/// Judges a box the detector called `label` by its piece's cosine with each
/// name of the list.
pub fn judge(label: &str, score: f32, cosines: &[f32]) -> Verdict {
    let labels = &NAMES.labels;
    let Some(own) = labels.iter().position(|l| *l == label) else {
        return Verdict::Keep;
    };
    let Some((best, &top)) = cosines
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .filter(|_| cosines.len() == labels.len())
    else {
        return Verdict::Keep;
    };
    if best == own {
        return Verdict::Keep;
    }
    let share = 1.0
        / cosines
            .iter()
            .map(|c| (SCALE * (c - top)).exp())
            .sum::<f32>();
    let needed = if score >= FIRM { VERY_SURE } else { SURE };
    if share >= needed && labels[best] != PERSON {
        return Verdict::Rename(labels[best], share);
    }
    if score < DOUBTFUL && cosines.iter().filter(|c| **c > cosines[own]).count() >= FAR {
        return Verdict::Drop;
    }
    Verdict::Keep
}

/// How much of two boxes together is in both.
fn overlap(a: Rect, b: Rect) -> f64 {
    let w = ((a.x + a.w).min(b.x + b.w) - a.x.max(b.x)).max(0.0);
    let h = ((a.y + a.h).min(b.y + b.h) - a.y.max(b.y)).max(0.0);
    let both = w * h;
    both / (a.w * a.h + b.w * b.h - both)
}

/// What a detector found, with one name a thing: where two boxes are on the
/// same thing the surer one stays. A person is never taken for a thing.
pub fn finish(mut found: Vec<Found>) -> Described {
    found.sort_by(|a, b| b.score.unwrap_or(0.0).total_cmp(&a.score.unwrap_or(0.0)));
    let mut kept: Vec<Found> = Vec::new();
    for f in found {
        let again = kept.iter().any(|k| {
            let least = if k.label == f.label {
                SAME
            } else if k.label == PERSON || f.label == PERSON {
                return false;
            } else {
                SAME_PLACE
            };
            overlap(k.at, f.at) >= least
        });
        if !again {
            kept.push(f);
        }
    }
    let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
    for f in &kept {
        *counts.entry(&f.label).or_default() += 1;
    }
    Described {
        description: None,
        objects: counts
            .into_iter()
            .map(|(label, count)| ObjectCount {
                label: label.to_owned(),
                count,
            })
            .collect(),
        found: kept,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn found(label: &str, score: f32, x: f64) -> Found {
        Found {
            label: label.into(),
            score: Some(score),
            at: Rect {
                x,
                y: 0.2,
                w: 0.5,
                h: 0.5,
            },
            kind: Kind::Object,
            likeness: None,
        }
    }

    /// Cosines with every name at 0.1 but these.
    fn cosines(these: &[(&str, f32)]) -> Vec<f32> {
        NAMES
            .labels
            .iter()
            .map(|l| {
                these
                    .iter()
                    .find(|(t, _)| t == l)
                    .map_or(0.1, |(_, cosine)| *cosine)
            })
            .collect()
    }

    #[test]
    fn the_list_starts_with_the_detectors_names_and_has_none_twice() {
        let labels = &NAMES.labels;
        assert_eq!(labels.iter().collect::<HashSet<_>>().len(), labels.len());
        let config = serde_json::from_str(include_str!("hf_fixtures/dfine_config.json")).unwrap();
        let pre =
            serde_json::from_str(include_str!("hf_fixtures/dfine_preprocessor.json")).unwrap();
        let detector = super::super::detect::parse(&config, &pre).unwrap();
        assert_eq!(labels[..DETECTORS], detector.labels[..]);
        let at = |l: &str| labels.iter().position(|x| *x == l).unwrap();
        assert_eq!(prompts()[at("crocodile")], "a crocodile.");
        assert_eq!(prompts()[at("umbrella")], "an umbrella.");
        assert_eq!(prompts()[at("mouse")], "a computer mouse.");
    }

    #[test]
    fn a_sure_second_name_replaces_the_detectors() {
        let croc = cosines(&[("crocodile", 0.30), ("sheep", 0.20)]);
        assert!(matches!(
            judge("sheep", 0.51, &croc),
            Verdict::Rename("crocodile", share) if share > 0.95
        ));
        // It was right, or the names are too close to choose.
        assert_eq!(judge("crocodile", 0.8, &croc), Verdict::Keep);
        let close = cosines(&[("dog", 0.300), ("wolf", 0.301), ("fox", 0.300)]);
        assert_eq!(judge("dog", 0.6, &close), Verdict::Keep);
        // A detector that is very sure itself is harder to overrule.
        let likely = cosines(&[("cake", 0.295), ("muffin", 0.30)]);
        assert!(matches!(
            judge("cake", 0.8, &likely),
            Verdict::Rename("muffin", _)
        ));
        assert_eq!(judge("cake", 0.95, &likely), Verdict::Keep);
        // Somebody in front of a bench is found as a person already.
        let person = cosines(&[("person", 0.30)]);
        assert_eq!(judge("bench", 0.8, &person), Verdict::Keep);
        // Damaged numbers change nothing.
        assert_eq!(judge("sheep", 0.5, &[0.1]), Verdict::Keep);
    }

    #[test]
    fn a_doubtful_box_that_looks_like_anything_else_goes() {
        let mut far = cosines(&[("sun", 0.12), ("moon", 0.12), ("orange", 0.12)]);
        let own = NAMES.labels.iter().position(|l| *l == "traffic light");
        far[own.unwrap()] = 0.05;
        assert_eq!(judge("traffic light", 0.68, &far), Verdict::Drop);
        assert_eq!(judge("traffic light", 0.75, &far), Verdict::Keep);
    }

    #[test]
    fn a_clip_model_makes_the_objects_found_again_once() {
        use crate::tagging::catalogue::{Catalogue, Method, ModelChoice};
        use crate::tagging::runtime::Active;
        use crate::tagging::tagger::Tagger;

        let real = Catalogue::real();
        let clip = real.get("clip-base-q8").unwrap();
        let of = |method: Method, looker| {
            let model: &'static ModelChoice = Box::leak(Box::new(ModelChoice { method, ..*clip }));
            let t: Tagger = serde_json::from_value(serde_json::json!({
                "id": "t-1", "name": "Objects", "method": method, "model": model.id,
            }))
            .unwrap();
            Active::of(&t, model).unwrap().with_second_look(looker)
        };
        let alone = of(Method::Detect, None);
        let with = of(Method::Detect, Some(clip));
        assert_eq!(with.looker.map(|l| l.id), Some("clip-base-q8"));
        assert_eq!(with.options_hash, format!("{}-look1", alone.options_hash));
        // Another CLIP model does not make them found again.
        let larger = of(Method::Detect, real.get("clip-large-q8"));
        assert_eq!(larger.options_hash, with.options_hash);
        // Only objects are looked at again.
        let faces = of(Method::FindFaces, Some(clip));
        assert!(faces.looker.is_none() && !faces.options_hash.contains("look"));
    }

    #[test]
    fn only_general_names_are_looked_at() {
        assert!(looks_at(&found("sheep", 0.5, 0.0)));
        assert!(!looks_at(&found("person", 0.5, 0.0)));
        assert!(!looks_at(&found("crocodile", 0.5, 0.0)));
        assert!(!looks_at(&found("nest box", 0.5, 0.0)));
    }

    #[test]
    fn one_thing_has_one_name() {
        let out = finish(vec![
            found("sheep", 0.51, 0.0),
            found("elephant", 0.71, 0.0),
            found("person", 0.6, 0.0),
            found("sheep", 0.6, 0.4),
        ]);
        let labels: Vec<&str> = out.found.iter().map(|f| f.label.as_str()).collect();
        assert_eq!(labels, ["elephant", "person", "sheep"]);
        assert!(out.objects.iter().all(|o| o.count == 1));
    }

    #[test]
    fn the_piece_is_a_square_around_the_box() {
        let rgb = RgbImage::from_pixel(1000, 500, Rgb([1, 2, 3]));
        let at = |x, y, w, h| Rect { x, y, w, h };
        let p = piece(&rgb, at(0.4, 0.4, 0.2, 0.2)).unwrap();
        assert_eq!(p.dimensions(), (220, 220));
        assert_eq!(p.get_pixel(0, 0), &Rgb([1, 2, 3]));
        // At the edge, grey fills it up.
        let wide = piece(&rgb, at(0.0, 0.0, 1.0, 1.0)).unwrap();
        assert_eq!(wide.dimensions(), (1000, 1000));
        assert_eq!(wide.get_pixel(0, 0), &GREY);
        assert!(piece(&rgb, at(0.5, 0.5, 0.05, 0.05)).is_none());
    }
}
