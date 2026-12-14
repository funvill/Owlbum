//! Image classifiers added from Hugging Face (docs/07-tagging.md, "Custom
//! models"): reading a model's labels and picture settings from its JSON
//! files, preparing the picture, and turning the model's scores into
//! species. Pure functions; the ONNX runner in [`super::onnx`] and the
//! check at Add time in [`super::hf`] share them.

use image::RgbImage;
use image::imageops::FilterType;
use serde_json::Value;

use super::results::KeywordScore;
use crate::regions::{Found, Rect};

/// The most species a photo keeps.
pub const MAX_SPECIES: usize = 3;
/// The smallest score a species needs.
pub const SPECIES_THRESHOLD: f32 = 0.25;
/// The most labels a model may have.
pub const MAX_LABELS: usize = 100_000;
/// The longest label kept, in characters.
const MAX_LABEL_CHARS: usize = 100;

/// How the picture is brought to the model's size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Resize {
    /// Squash to exactly this width and height.
    Exact { width: u32, height: u32 },
    /// Scale so the shorter side is this long, keeping the shape.
    ShortestEdge(u32),
}

/// What a classifier needs: its labels and how it wants its picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    /// Cleaned labels, in output order.
    pub labels: Vec<String>,
    pub resize: Resize,
    /// Crop the centre to this width and height after resizing.
    pub crop: Option<(u32, u32)>,
    /// Multiplies each 0–255 value before the mean is taken off.
    pub rescale: f32,
    pub mean: [f32; 3],
    pub std: [f32; 3],
    pub filter: FilterType,
    /// Scores are independent (sigmoid) rather than shares (softmax).
    pub multi_label: bool,
}

impl Spec {
    /// The width and height of the picture given to the model.
    pub fn input_size(&self) -> (u32, u32) {
        match (self.crop, self.resize) {
            (Some(c), _) => c,
            (None, Resize::Exact { width, height }) => (width, height),
            (None, Resize::ShortestEdge(s)) => (s, s),
        }
    }

    /// Makes the picture exactly `width` × `height` when the model's input
    /// is fixed at a size the JSON files do not give.
    pub fn fit_to(&mut self, width: u32, height: u32) {
        if self.input_size() != (width, height) {
            self.resize = Resize::Exact { width, height };
            self.crop = None;
        }
    }
}

fn num(v: &Value) -> Option<u32> {
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| n > 0 && n <= 4096)
}

fn triple(v: &Value) -> Option<[f32; 3]> {
    let list: Vec<f32> = v
        .as_array()?
        .iter()
        .map(|x| x.as_f64().map(|f| f as f32))
        .collect::<Option<_>>()?;
    match list.as_slice() {
        [a] => Some([*a; 3]),
        [a, b, c] => Some([*a, *b, *c]),
        _ => None,
    }
}

/// PIL's resampling numbers, and timm's names.
fn filter_of(v: &Value) -> FilterType {
    match (v.as_u64(), v.as_str()) {
        (Some(0), _) | (_, Some("nearest")) => FilterType::Nearest,
        (Some(1), _) | (_, Some("lanczos")) => FilterType::Lanczos3,
        (Some(3), _) | (_, Some("bicubic")) => FilterType::CatmullRom,
        _ => FilterType::Triangle,
    }
}

/// A label fit to be a keyword: `_` read as a space, a leading WordNet id
/// (`n01440764`) and anything after the first comma dropped, spaces
/// collapsed, lower case, at most 100 characters.
pub fn clean_label(raw: &str) -> String {
    let mut s = raw.replace('_', " ");
    let trimmed = s.trim_start();
    if trimmed.len() > 9
        && trimmed.starts_with('n')
        && trimmed[1..9].bytes().all(|b| b.is_ascii_digit())
        && trimmed[9..].starts_with([' ', ','])
    {
        s = trimmed[9..].trim_start_matches([' ', ',']).to_owned();
    }
    let first = s.split(',').next().unwrap_or("");
    let joined = first.split_whitespace().collect::<Vec<_>>().join(" ");
    joined
        .to_lowercase()
        .chars()
        .take(MAX_LABEL_CHARS)
        .collect()
}

/// True when the labels are names a person can read: not `LABEL_3`, and
/// most of them have letters (not species numbers).
pub fn labels_are_names(labels: &[String]) -> bool {
    let placeholder = |l: &str| {
        l.strip_prefix("label ")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    let named = labels
        .iter()
        .filter(|l| !placeholder(l) && l.chars().filter(|c| c.is_alphabetic()).count() >= 2)
        .count();
    !labels.is_empty() && named * 2 > labels.len()
}

/// The labels of `config.json`: `id2label` (transformers) or
/// `label_names` (timm), in output order.
pub(crate) fn labels(config: &Value) -> Result<Vec<String>, String> {
    let raw: Vec<String> = if let Some(map) = config["id2label"].as_object() {
        let mut out = vec![None; map.len()];
        for (k, v) in map {
            let i: usize = k
                .parse()
                .map_err(|_| "config.json has a label id that is not a number".to_owned())?;
            let slot = out
                .get_mut(i)
                .ok_or_else(|| "config.json's label ids have gaps".to_owned())?;
            *slot = Some(v.as_str().unwrap_or_default().to_owned());
        }
        out.into_iter()
            .collect::<Option<_>>()
            .ok_or_else(|| "config.json's label ids have gaps".to_owned())?
    } else if let Some(list) = config["label_names"].as_array() {
        list.iter()
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .collect()
    } else {
        return Err("config.json has no labels".to_owned());
    };
    if raw.len() < 2 {
        return Err("it has fewer than 2 labels".to_owned());
    }
    if raw.len() > MAX_LABELS {
        return Err(format!("it has more than {MAX_LABELS} labels"));
    }
    let cleaned: Vec<String> = raw.iter().map(|l| named(&clean_label(l))).collect();
    if !labels_are_names(&cleaned) {
        return Err("its labels are numbers, not names".to_owned());
    }
    Ok(cleaned)
}

/// A cleaned label as it is shown (issue 310): a `genus species` name in
/// the species list compiled into Owlbum becomes its common name.
pub fn named(label: &str) -> String {
    if label.split_whitespace().count() == 2
        && let Some(common) = super::zeroshot::common_name(label)
    {
        return common.to_lowercase();
    }
    label.to_owned()
}

/// Reads a classifier's spec from its `config.json` and, for the
/// transformers layout, its `preprocessor_config.json`. The error is a
/// reason for "This model can't be used: {reason}".
pub fn parse(config: &Value, preprocessor: Option<&Value>) -> Result<Spec, String> {
    let labels = labels(config)?;
    let multi_label = config["problem_type"].as_str() == Some("multi_label_classification");
    if let Some(p) = preprocessor {
        return transformers(p, labels, multi_label);
    }
    let cfg = &config["pretrained_cfg"];
    if cfg.is_object() {
        return timm(cfg, labels, multi_label);
    }
    Err("it has no picture settings (preprocessor_config.json)".to_owned())
}

fn transformers(p: &Value, labels: Vec<String>, multi_label: bool) -> Result<Spec, String> {
    let bad = |what: &str| format!("preprocessor_config.json has no usable {what}");
    let size = &p["size"];
    let crop_size = &p["crop_size"];
    let crop_given = || match (num(&crop_size["width"]), num(&crop_size["height"])) {
        (Some(w), Some(h)) => Some((w, h)),
        _ => num(crop_size).map(|s| (s, s)),
    };
    let do_crop = p["do_center_crop"]
        .as_bool()
        .unwrap_or(crop_given().is_some());
    let (resize, crop) = if let (Some(w), Some(h)) = (num(&size["width"]), num(&size["height"])) {
        (
            Resize::Exact {
                width: w,
                height: h,
            },
            None,
        )
    } else if let Some(s) = num(&size["shortest_edge"]) {
        match p["crop_pct"].as_f64().filter(|c| *c > 0.0 && *c <= 1.0) {
            // ConvNeXt: below 384 it resizes to s / crop_pct and crops s.
            Some(pct) if s < 384 => (
                Resize::ShortestEdge((f64::from(s) / pct).round() as u32),
                Some((s, s)),
            ),
            Some(_) => (
                Resize::Exact {
                    width: s,
                    height: s,
                },
                None,
            ),
            None => (Resize::ShortestEdge(s), None),
        }
    } else if let Some(s) = num(size) {
        (
            Resize::Exact {
                width: s,
                height: s,
            },
            None,
        )
    } else {
        return Err(bad("size"));
    };
    let crop = match (crop, do_crop) {
        (Some(c), _) => Some(c),
        (None, true) => crop_given(),
        (None, false) => None,
    };
    let crop = match (crop, resize) {
        // A shortest-edge resize with no crop: the centre square.
        (None, Resize::ShortestEdge(s)) => Some((s, s)),
        (c, _) => c,
    };
    let normalise = p["do_normalize"].as_bool().unwrap_or(true);
    let (mean, std) = if normalise {
        (
            triple(&p["image_mean"]).ok_or_else(|| bad("image_mean"))?,
            triple(&p["image_std"]).ok_or_else(|| bad("image_std"))?,
        )
    } else {
        ([0.0; 3], [1.0; 3])
    };
    if std.iter().any(|s| *s <= 0.0) {
        return Err(bad("image_std"));
    }
    let rescale = if p["do_rescale"].as_bool().unwrap_or(true) {
        p["rescale_factor"]
            .as_f64()
            .map_or(1.0 / 255.0, |f| f as f32)
    } else {
        1.0
    };
    Ok(Spec {
        labels,
        resize,
        crop,
        rescale,
        mean,
        std,
        filter: filter_of(&p["resample"]),
        multi_label,
    })
}

fn timm(cfg: &Value, labels: Vec<String>, multi_label: bool) -> Result<Spec, String> {
    let bad = |what: &str| format!("config.json's pretrained_cfg has no usable {what}");
    let size = cfg["input_size"]
        .as_array()
        .ok_or_else(|| bad("input_size"))?;
    let (Some(h), Some(w)) = (size.get(1).and_then(num), size.get(2).and_then(num)) else {
        return Err(bad("input_size"));
    };
    let pct = cfg["crop_pct"]
        .as_f64()
        .filter(|c| *c > 0.0 && *c <= 1.0)
        .unwrap_or(0.875);
    let edge = (f64::from(h.min(w)) / pct).floor() as u32;
    let std = triple(&cfg["std"]).ok_or_else(|| bad("std"))?;
    if std.iter().any(|s| *s <= 0.0) {
        return Err(bad("std"));
    }
    Ok(Spec {
        labels,
        resize: Resize::ShortestEdge(edge.max(h.max(w))),
        crop: Some((w, h)),
        rescale: 1.0 / 255.0,
        mean: triple(&cfg["mean"]).ok_or_else(|| bad("mean"))?,
        std,
        filter: filter_of(&cfg["interpolation"]),
        multi_label,
    })
}

/// The picture as a `[1, 3, h, w]` tensor's numbers, and its shape.
pub fn tensor(spec: &Spec, rgb: &RgbImage) -> (Vec<i64>, Vec<f32>) {
    let resized = match spec.resize {
        Resize::Exact { width, height } => image::imageops::resize(rgb, width, height, spec.filter),
        Resize::ShortestEdge(edge) => {
            let (w, h) = rgb.dimensions();
            let s = edge as f32 / w.min(h).max(1) as f32;
            let nw = ((w as f32 * s).round() as u32).max(1);
            let nh = ((h as f32 * s).round() as u32).max(1);
            image::imageops::resize(rgb, nw, nh, spec.filter)
        }
    };
    let img = match spec.crop {
        Some((cw, ch)) => {
            let (w, h) = resized.dimensions();
            let base = if w < cw || h < ch {
                image::imageops::resize(&resized, w.max(cw), h.max(ch), spec.filter)
            } else {
                resized
            };
            let (w, h) = base.dimensions();
            image::imageops::crop_imm(&base, (w - cw) / 2, (h - ch) / 2, cw, ch).to_image()
        }
        None => resized,
    };
    let (w, h) = img.dimensions();
    let plane = (w * h) as usize;
    let mut data = vec![0f32; plane * 3];
    for (i, px) in img.pixels().enumerate() {
        for c in 0..3 {
            data[c * plane + i] = (f32::from(px[c]) * spec.rescale - spec.mean[c]) / spec.std[c];
        }
    }
    (vec![1, 3, i64::from(h), i64::from(w)], data)
}

/// Checks a model's input and output shapes (`-1` for a free dimension)
/// against the spec, fitting the spec to a fixed input size. The error is
/// a reason for a failed load.
pub fn check_shapes(spec: &mut Spec, input: &[i64], output: &[i64]) -> Result<(), String> {
    let free_or = |d: i64, n: i64| d < 0 || d == n;
    let image_input = input.len() == 4 && free_or(input[0], 1) && free_or(input[1], 3);
    if !image_input {
        return Err(format!(
            "its input is {input:?}, not a picture [batch, 3, height, width]"
        ));
    }
    if let (Ok(h), Ok(w)) = (u32::try_from(input[2]), u32::try_from(input[3])) {
        spec.fit_to(w, h);
    }
    let labels = spec.labels.len() as i64;
    let scores_output = output.len() == 2 && free_or(output[0], 1) && free_or(output[1], labels);
    if !scores_output {
        return Err(format!(
            "its output is {output:?}, not one score for each of its {labels} labels"
        ));
    }
    Ok(())
}

/// The species from one picture's raw scores: softmax shares (or sigmoid
/// scores for a multi-label model) of at least `threshold`, best first
/// (ties by label order), one entry for each label, at most
/// [`MAX_SPECIES`].
pub fn species(spec: &Spec, logits: &[f32], threshold: f32) -> Vec<KeywordScore> {
    top_labels(spec, logits, threshold, MAX_SPECIES)
}

/// [`species`] with any cap: at most `max` labels.
pub fn top_labels(spec: &Spec, logits: &[f32], threshold: f32, max: usize) -> Vec<KeywordScore> {
    best_of(spec, &scores(spec, logits), threshold, max)
}

/// One picture's scores from its raw output: softmax shares, or sigmoid
/// scores for a multi-label model. One for each label.
pub fn scores(spec: &Spec, logits: &[f32]) -> Vec<f32> {
    let n = logits.len().min(spec.labels.len());
    let logits = &logits[..n];
    if spec.multi_label {
        logits.iter().map(|x| 1.0 / (1.0 + (-x).exp())).collect()
    } else {
        let top = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let exps: Vec<f32> = logits.iter().map(|x| (x - top).exp()).collect();
        let sum: f32 = exps.iter().sum::<f32>().max(f32::MIN_POSITIVE);
        exps.iter().map(|e| e / sum).collect()
    }
}

/// The highest of a picture's scores (0 for none).
pub fn top(scores: &[f32]) -> f32 {
    scores
        .iter()
        .copied()
        .filter(|s| s.is_finite())
        .fold(0.0, f32::max)
}

/// Look closer (issue 310): each label's better score of the whole photo
/// and the part of it the model is surest about. Only that one part
/// counts: a label that is best in some other part is most often the
/// model guessing at a patch of fur, bark or water.
pub fn keep_best(best: &mut Vec<f32>, scores: &[f32]) {
    if best.is_empty() {
        best.extend_from_slice(scores);
        return;
    }
    for (b, s) in best.iter_mut().zip(scores) {
        if s.is_finite() && *s > *b {
            *b = *s;
        }
    }
}

/// Look closer's boxes (issue 330): the part at `at`, once for each label
/// of `kept` whose score is the part's. A label the `whole` picture scored
/// as well as the part gets none, since the part did not decide it. The
/// first part of a square picture is the whole of it, which says nothing.
pub fn part_boxes(spec: &Spec, whole: &[f32], kept: &[KeywordScore], at: Rect) -> Vec<Found> {
    if at.w >= 1.0 && at.h >= 1.0 {
        return Vec::new();
    }
    kept.iter()
        .filter(|k| {
            !spec
                .labels
                .iter()
                .zip(whole)
                .any(|(label, score)| *label == k.label && *score >= k.score)
        })
        .map(|k| Found {
            label: k.label.clone(),
            score: Some(k.score),
            at,
            kind: crate::regions::Kind::Part,
            likeness: None,
        })
        .collect()
}

/// The parts of a picture Look closer gives the model, after the whole
/// picture (issue 310): squares the picture's full height (or width), then
/// half of it, each size overlapping its neighbours by half and reaching
/// every edge. A size smaller than `least` (the model's input side) is
/// left out, as it would only be enlarged.
pub fn parts(width: u32, height: u32, least: u32) -> Vec<(u32, u32, u32)> {
    let short = width.min(height);
    let mut out = Vec::new();
    for side in [short, short / 2] {
        if side == 0 || side < least {
            continue;
        }
        let along = |length: u32| -> Vec<u32> {
            let room = length - side;
            if room == 0 {
                return vec![0];
            }
            let steps = room.div_ceil((side / 2).max(1));
            (0..=steps)
                .map(|i| (u64::from(room) * u64::from(i) / u64::from(steps)) as u32)
                .collect()
        };
        for y in along(height) {
            for x in along(width) {
                out.push((x, y, side));
            }
        }
    }
    out
}

/// The labels from scores already made (one for each label): at least
/// `threshold`, best first (ties by label order), one entry for each
/// label, at most `max`.
pub fn best_of(spec: &Spec, scores: &[f32], threshold: f32, max: usize) -> Vec<KeywordScore> {
    let n = scores.len().min(spec.labels.len());
    let mut order: Vec<usize> = (0..n)
        .filter(|&i| scores[i].is_finite() && scores[i] >= threshold)
        .collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    let mut out: Vec<KeywordScore> = Vec::new();
    for i in order {
        let label = &spec.labels[i];
        if label.is_empty() || out.iter().any(|k| &k.label == label) {
            continue;
        }
        out.push(KeywordScore {
            label: label.clone(),
            score: scores[i],
        });
        if out.len() >= max {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture(name: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/tagging/hf_fixtures")
            .join(name);
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    fn bird() -> Spec {
        parse(
            &fixture("bird_config.json"),
            Some(&fixture("bird_preprocessor_config.json")),
        )
        .unwrap()
    }

    #[test]
    fn the_bird_classifier_reads_its_labels_and_settings() {
        let s = bird();
        assert_eq!(s.labels.len(), 525);
        assert_eq!(s.labels[0], "abbotts babbler");
        assert!(s.labels.contains(&"northern flicker".to_owned()));
        // do_center_crop is false, so crop_size (289) is not used.
        assert_eq!(
            s.resize,
            Resize::Exact {
                width: 260,
                height: 260
            }
        );
        assert_eq!(s.crop, None);
        assert_eq!(s.input_size(), (260, 260));
        assert_eq!(s.filter, FilterType::Nearest);
        assert!((s.mean[0] - 0.485).abs() < 1e-6);
        assert!((s.std[2] - 0.474_341_63).abs() < 1e-6);
        assert!(!s.multi_label);
    }

    #[test]
    fn labels_are_cleaned_for_keywords() {
        assert_eq!(clean_label("NORTHERN_FLICKER"), "northern flicker");
        assert_eq!(clean_label("n01440764 tench, Tinca tinca"), "tench");
        assert_eq!(clean_label("  Blue   Jay "), "blue jay");
        assert_eq!(clean_label(&"x".repeat(300)).len(), 100);
    }

    #[test]
    fn numbers_and_placeholders_are_not_names() {
        let s = |v: &[&str]| v.iter().map(|x| clean_label(x)).collect::<Vec<_>>();
        assert!(!labels_are_names(&s(&["1355868", "1355869", "1355870"])));
        assert!(!labels_are_names(&s(&["LABEL_0", "LABEL_1"])));
        assert!(labels_are_names(&s(&["robin", "wren", "42"])));
        let numbers = json!({ "label_names": ["1355868", "1355869"], "pretrained_cfg": {} });
        assert_eq!(
            parse(&numbers, None).unwrap_err(),
            "its labels are numbers, not names"
        );
    }

    #[test]
    fn label_ids_must_run_from_zero_without_gaps() {
        let gap = json!({ "id2label": { "0": "robin", "2": "wren" } });
        assert!(parse(&gap, None).unwrap_err().contains("gaps"));
        let one = json!({ "id2label": { "0": "robin" } });
        assert!(parse(&one, None).unwrap_err().contains("fewer than 2"));
        let none = json!({ "architectures": ["X"] });
        assert!(parse(&none, None).unwrap_err().contains("no labels"));
        let no_pre = json!({ "id2label": { "0": "robin", "1": "wren" } });
        assert!(
            parse(&no_pre, None)
                .unwrap_err()
                .contains("picture settings")
        );
    }

    #[test]
    fn a_convnext_resizes_by_crop_pct_and_crops_the_centre() {
        let cfg = json!({ "id2label": { "0": "robin", "1": "wren" } });
        let pre = json!({
            "size": { "shortest_edge": 224 }, "crop_pct": 0.875, "resample": 3,
            "image_mean": [0.485, 0.456, 0.406], "image_std": [0.229, 0.224, 0.225]
        });
        let s = parse(&cfg, Some(&pre)).unwrap();
        assert_eq!(s.resize, Resize::ShortestEdge(256));
        assert_eq!(s.crop, Some((224, 224)));
        assert_eq!(s.filter, FilterType::CatmullRom);
    }

    #[test]
    fn a_timm_model_reads_pretrained_cfg() {
        let cfg = json!({
            "label_names": ["robin", "wren", "owl"],
            "pretrained_cfg": {
                "input_size": [3, 224, 224], "crop_pct": 0.875, "interpolation": "bicubic",
                "mean": [0.5, 0.5, 0.5], "std": [0.5, 0.5, 0.5]
            }
        });
        let s = parse(&cfg, None).unwrap();
        assert_eq!(s.resize, Resize::ShortestEdge(256));
        assert_eq!(s.crop, Some((224, 224)));
        assert_eq!(s.input_size(), (224, 224));
        let multi = json!({
            "id2label": { "0": "robin", "1": "wren" },
            "problem_type": "multi_label_classification"
        });
        let pre = json!({ "size": 32, "image_mean": [0.5], "image_std": [0.5] });
        let m = parse(&multi, Some(&pre)).unwrap();
        assert!(m.multi_label);
        assert_eq!(m.mean, [0.5; 3]);
    }

    #[test]
    fn the_picture_is_resized_cropped_and_normalised() {
        let mut s = bird();
        s.resize = Resize::ShortestEdge(4);
        s.crop = Some((4, 4));
        s.mean = [0.5; 3];
        s.std = [0.5; 3];
        // 8 × 4, left half black, right half white: the centre crop of the
        // 8 × 4 resize keeps both halves.
        let img = RgbImage::from_fn(8, 4, |x, _| {
            if x < 4 {
                image::Rgb([0, 0, 0])
            } else {
                image::Rgb([255, 255, 255])
            }
        });
        let (shape, data) = tensor(&s, &img);
        assert_eq!(shape, [1, 3, 4, 4]);
        assert_eq!(data.len(), 48);
        assert!((data[0] - -1.0).abs() < 1e-5, "black is -1");
        assert!((data[3] - 1.0).abs() < 1e-5, "white is 1");
        // Exact resize ignores the shape.
        s.resize = Resize::Exact {
            width: 5,
            height: 3,
        };
        s.crop = None;
        assert_eq!(tensor(&s, &img).0, [1, 3, 3, 5]);
    }

    #[test]
    fn shapes_are_checked_and_a_fixed_input_wins() {
        let mut s = bird();
        assert!(check_shapes(&mut s, &[-1, 3, 260, 260], &[-1, 525]).is_ok());
        check_shapes(&mut s, &[1, 3, 300, 280], &[1, 525]).unwrap();
        assert_eq!(s.input_size(), (280, 300));
        assert!(check_shapes(&mut s, &[1, 3, -1, -1], &[1, 525]).is_ok());
        assert!(
            check_shapes(&mut s, &[1, 1, 260, 260], &[1, 525])
                .unwrap_err()
                .contains("input")
        );
        assert!(check_shapes(&mut s, &[1, 260, 260], &[1, 525]).is_err());
        assert!(
            check_shapes(&mut s, &[1, 3, 260, 260], &[1, 1000])
                .unwrap_err()
                .contains("525")
        );
        assert!(check_shapes(&mut s, &[1, 3, 260, 260], &[1, 525, 1]).is_err());
    }

    #[test]
    fn species_are_the_best_shares_above_the_threshold() {
        let mut s = bird();
        s.labels = ["robin", "wren", "owl", "jay", "wren"]
            .map(String::from)
            .to_vec();
        // Softmax of [2, 1, 3, 0, 1]: owl 0.61, robin 0.22, wren 0.08 …
        let got = species(&s, &[2.0, 1.0, 3.0, 0.0, 1.0], 0.2);
        let labels: Vec<&str> = got.iter().map(|k| k.label.as_str()).collect();
        assert_eq!(labels, ["owl", "robin"]);
        assert!((got.iter().map(|k| k.score).sum::<f32>() - 0.81).abs() < 0.01);
        // At most 3, and one entry for a repeated label.
        let flat = species(&s, &[1.0; 5], 0.0);
        let labels: Vec<&str> = flat.iter().map(|k| k.label.as_str()).collect();
        assert_eq!(labels, ["robin", "wren", "owl"]);
        // Sigmoid for a multi-label model.
        s.multi_label = true;
        let got = species(&s, &[3.0, -3.0, 0.0, 5.0, -1.0], 0.5);
        let labels: Vec<&str> = got.iter().map(|k| k.label.as_str()).collect();
        assert_eq!(labels, ["jay", "robin", "owl"]);
        assert!(species(&s, &[f32::NAN; 5], 0.1).is_empty());
    }

    /// Issue 330: only a label the part scored better has the part's box,
    /// whatever the order of labels.
    #[test]
    fn only_labels_the_part_decided_get_its_box() {
        let mut spec = bird();
        spec.labels = ["wren", "robin", "owl", "robin"].map(String::from).to_vec();
        let whole = [0.6, 0.1, 0.5, 0.2];
        let part = [0.3, 0.1, 0.5, 0.9];
        let mut best = whole.to_vec();
        keep_best(&mut best, &part);
        let kept = best_of(&spec, &best, 0.4, 5);
        let labels: Vec<&str> = kept.iter().map(|k| k.label.as_str()).collect();
        assert_eq!(labels, ["robin", "wren", "owl"]);
        let at = Rect {
            x: 0.25,
            y: 0.0,
            w: 0.5,
            h: 0.75,
        };
        assert_eq!(
            part_boxes(&spec, &whole, &kept, at),
            [Found {
                label: "robin".into(),
                score: Some(0.9),
                at,
                kind: crate::regions::Kind::Part,
                likeness: None,
            }]
        );
        assert!(part_boxes(&spec, &part, &best_of(&spec, &part, 0.4, 5), at).is_empty());
        let all = Rect {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        };
        assert!(part_boxes(&spec, &whole, &kept, all).is_empty());
    }

    #[test]
    fn look_closer_parts_reach_every_edge_and_overlap_by_half() {
        // The medium thumbnail of a 6000 × 4000 photo, a 336 model.
        let all = parts(1600, 1067, 336);
        let full: Vec<_> = all.iter().filter(|p| p.2 == 1067).collect();
        assert_eq!(full.len(), 2);
        assert_eq!((full[0].0, full[1].0), (0, 533));
        let half: Vec<_> = all.iter().filter(|p| p.2 == 533).collect();
        assert_eq!(half.len(), 6 * 4);
        for (x, y, side) in &all {
            assert!(x + side <= 1600 && y + side <= 1067);
        }
        assert!(half.iter().any(|p| p.0 + p.2 == 1600 && p.1 + p.2 == 1067));
        // Steps are at most half a part.
        let xs: Vec<u32> = half.iter().filter(|p| p.1 == 0).map(|p| p.0).collect();
        assert!(xs.windows(2).all(|w| w[1] - w[0] <= 533 / 2 + 1));
        // A part smaller than the model's input is left out.
        assert!(parts(600, 400, 336).iter().all(|p| p.2 == 400));
        assert_eq!(parts(336, 336, 336), [(0, 0, 336)]);
    }

    #[test]
    fn each_label_keeps_its_best_score_over_the_parts() {
        let mut best = Vec::new();
        keep_best(&mut best, &[0.1, 0.8, 0.1]);
        keep_best(&mut best, &[0.7, 0.2, f32::NAN]);
        assert_eq!(best, [0.7, 0.8, 0.1]);
        let s = Spec {
            labels: vec!["heron".into(), "maple".into(), "jay".into()],
            ..bird()
        };
        let got = best_of(&s, &best, 0.5, 3);
        let labels: Vec<&str> = got.iter().map(|k| k.label.as_str()).collect();
        assert_eq!(labels, ["maple", "heron"]);
        assert_eq!(top(&[0.1, f32::NAN, 0.6]), 0.6);
        assert_eq!(top(&[]), 0.0);
    }

    #[test]
    fn scientific_labels_show_their_common_names() {
        assert_eq!(named("ardea herodias"), "great blue heron");
        assert_eq!(named("Ardea  Herodias"), "great blue heron");
        assert_eq!(named("blue jay"), "blue jay");
        assert_eq!(named("not a species here"), "not a species here");
        let config = json!({
            "label_names": ["Ardea herodias", "Cyanocitta stelleri", "Nothing knownus"],
            "pretrained_cfg": {
                "input_size": [3, 336, 336],
                "crop_pct": 1.0,
                "mean": [0.5, 0.5, 0.5],
                "std": [0.5, 0.5, 0.5],
                "interpolation": "bicubic"
            }
        });
        let spec = parse(&config, None).unwrap();
        assert_eq!(
            spec.labels,
            ["great blue heron", "steller's jay", "nothing knownus"]
        );
    }
}
