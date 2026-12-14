//! Supported D-FINE detector layout, image input and object postprocessing.

use image::RgbImage;
use serde_json::Value;
use std::collections::BTreeMap;

use super::results::{Described, ObjectCount, Scoring};
use crate::regions::{Found, Rect};

pub const THRESHOLD: f32 = 0.5;
pub const MAX_OBJECTS: usize = 100;
pub const REPO: &str = "onnx-community/dfine_s_coco-ONNX";
pub const REVISION: &str = "a3cf03147a9b86c78475139115c8ac142577352d";

/// The checked converter links to ustc-community/dfine-small-coco, whose
/// model card states Apache-2.0. Do not extend this fallback to other pins.
pub fn original_licence(repo: &str, revision: &str) -> Option<&'static str> {
    (repo == REPO && revision == REVISION).then_some("apache-2.0")
}

#[derive(Debug, Clone)]
pub struct Spec {
    pub labels: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub queries: usize,
}

pub fn parse(config: &Value, pre: &Value) -> Result<Spec, String> {
    if config["model_type"].as_str() != Some("d_fine")
        || config["use_focal_loss"].as_bool() != Some(true)
    {
        return Err("only D-FINE detectors with focal scores are supported".into());
    }
    if pre["do_resize"].as_bool() != Some(true)
        || pre["do_normalize"].as_bool() != Some(false)
        || pre["do_pad"].as_bool() != Some(false)
        || pre["do_rescale"].as_bool() != Some(true)
        || pre["resample"].as_u64() != Some(2)
        || !pre["rescale_factor"]
            .as_f64()
            .is_some_and(|v| (v - 1.0 / 255.0).abs() < 1e-9)
        || pre["do_center_crop"].as_bool() == Some(true)
    {
        return Err(
            "the detector must resize RGB without padding or normalization, and rescale by 1/255"
                .into(),
        );
    }
    let size = |key| {
        pre["size"][key]
            .as_u64()
            .filter(|n| (32..=2048).contains(n))
            .map(|n| n as u32)
    };
    let (Some(width), Some(height), Some(queries)) = (
        size("width"),
        size("height"),
        config["num_queries"]
            .as_u64()
            .filter(|n| (1..=1000).contains(n)),
    ) else {
        return Err("the detector has no supported image size or query count".into());
    };
    let labels: Vec<String> = super::classify::labels(config)?
        .into_iter()
        .map(|label| {
            match label.as_str() {
                "motorbike" => "motorcycle",
                "aeroplane" => "airplane",
                "sofa" => "couch",
                "pottedplant" => "potted plant",
                "diningtable" => "dining table",
                "tvmonitor" => "tv",
                _ => &label,
            }
            .to_owned()
        })
        .collect();
    if labels.len() > 1000 || labels.iter().any(String::is_empty) {
        return Err("the detector has no supported list of object names".into());
    }
    Ok(Spec {
        labels,
        width,
        height,
        queries: queries as usize,
    })
}

pub fn tensor(spec: &Spec, rgb: &RgbImage) -> ([usize; 4], Vec<f32>) {
    let image = image::imageops::resize(
        rgb,
        spec.width,
        spec.height,
        image::imageops::FilterType::Triangle,
    );
    let plane = spec.width as usize * spec.height as usize;
    let mut data = vec![0.0; 3 * plane];
    for (i, p) in image.pixels().enumerate() {
        for c in 0..3 {
            data[c * plane + i] = f32::from(p[c]) / 255.0;
        }
    }
    ([1, 3, spec.height as usize, spec.width as usize], data)
}

pub fn check_shapes(
    spec: &Spec,
    input: &[i64],
    logits: &[i64],
    boxes: &[i64],
) -> Result<(), String> {
    let fits = |shape: &[i64], expected: &[i64]| {
        shape.len() == expected.len()
            && shape
                .iter()
                .zip(expected)
                .all(|(&got, &want)| got == -1 || got == want)
    };
    if !fits(
        input,
        &[1, 3, i64::from(spec.height), i64::from(spec.width)],
    ) || !fits(logits, &[1, spec.queries as i64, spec.labels.len() as i64])
        || !fits(boxes, &[1, spec.queries as i64, 4])
    {
        return Err("the detector's image, logits or pred_boxes shape is unsupported".into());
    }
    Ok(())
}

/// D-FINE's focal postprocessor ranks query/class pairs by sigmoid score,
/// without softmax or NMS. Boxes are normalized centre/size coordinates.
pub fn objects(
    spec: &Spec,
    logits: &[f32],
    boxes: &[f32],
    scoring: &Scoring,
) -> Result<Described, String> {
    if logits.len() != spec.queries * spec.labels.len()
        || boxes.len() != spec.queries * 4
        || !logits.iter().chain(boxes).all(|v| v.is_finite())
    {
        return Err("the detector returned damaged scores or boxes".into());
    }
    let sigmoid = |v: f32| {
        if v >= 0.0 {
            1.0 / (1.0 + (-v).exp())
        } else {
            let e = v.exp();
            e / (1.0 + e)
        }
    };
    let mut ranked: Vec<(usize, f32)> = logits
        .iter()
        .enumerate()
        .map(|(i, &v)| (i, sigmoid(v)))
        .filter(|(_, score)| *score >= scoring.threshold)
        .collect();
    ranked.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut found = Vec::new();
    for (i, score) in ranked.into_iter().take(spec.queries.min(scoring.max)) {
        let b = &boxes[(i / spec.labels.len()) * 4..][..4];
        if b[2] <= 0.0 || b[3] <= 0.0 {
            continue;
        }
        let (x, y, w, h) = (
            f64::from(b[0]),
            f64::from(b[1]),
            f64::from(b[2]),
            f64::from(b[3]),
        );
        if let Some(at) = Rect::between((x - w / 2.0, y - h / 2.0), (x + w / 2.0, y + h / 2.0)) {
            found.push(Found {
                label: spec.labels[i % spec.labels.len()].clone(),
                score: Some(score),
                at,
                kind: crate::regions::Kind::Object,
                likeness: None,
            });
        }
    }
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for f in &found {
        *counts.entry(f.label.clone()).or_default() += 1;
    }
    Ok(Described {
        description: None,
        objects: counts
            .into_iter()
            .map(|(label, count)| ObjectCount { label, count })
            .collect(),
        found,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> Spec {
        let config = serde_json::from_str(include_str!("hf_fixtures/dfine_config.json")).unwrap();
        let pre =
            serde_json::from_str(include_str!("hf_fixtures/dfine_preprocessor.json")).unwrap();
        parse(&config, &pre).unwrap()
    }

    fn scoring() -> Scoring {
        Scoring {
            threshold: 0.5,
            floor: None,
            max: 100,
            closer: false,
        }
    }

    #[test]
    fn the_pinned_layout_is_read_and_unsupported_preprocessing_is_refused() {
        let spec = spec();
        assert_eq!(
            (spec.width, spec.height, spec.queries, spec.labels.len()),
            (640, 640, 300, 80)
        );
        assert_eq!(spec.labels[3], "motorcycle");
        let mut config: Value =
            serde_json::from_str(include_str!("hf_fixtures/dfine_config.json")).unwrap();
        let mut pre: Value =
            serde_json::from_str(include_str!("hf_fixtures/dfine_preprocessor.json")).unwrap();
        pre["do_normalize"] = true.into();
        assert!(parse(&config, &pre).is_err());
        pre["do_normalize"] = false.into();
        config["model_type"] = "yolo".into();
        assert!(parse(&config, &pre).is_err());
    }

    #[test]
    fn input_is_rgb_planar_rescaled_and_stretched_without_padding() {
        let mut spec = spec();
        spec.width = 2;
        spec.height = 3;
        let rgb = RgbImage::from_pixel(4, 1, image::Rgb([255, 128, 0]));
        let (shape, data) = tensor(&spec, &rgb);
        assert_eq!(shape, [1, 3, 3, 2]);
        assert_eq!(&data[..6], &[1.0; 6]);
        assert!(
            data[6..12]
                .iter()
                .all(|v| (*v - 128.0 / 255.0).abs() < 1e-6)
        );
        assert_eq!(&data[12..], &[0.0; 6]);
    }

    #[test]
    fn focal_scores_become_clipped_boxes_and_counts_in_score_order() {
        let mut spec = spec();
        spec.queries = 3;
        let mut logits = vec![-20.0; spec.queries * spec.labels.len()];
        logits[0] = 4.0;
        logits[80] = 3.0;
        logits[160 + 3] = 2.0;
        let boxes = [0.5, 0.5, 0.2, 0.4, 0.1, 0.5, 0.4, 0.2, 0.8, 0.8, 0.2, 0.2];
        let out = objects(&spec, &logits, &boxes, &scoring()).unwrap();
        assert!(out.description.is_none());
        assert_eq!(out.found.len(), 3);
        assert_eq!(out.found[0].label, "person");
        assert!((out.found[0].at.x - 0.4).abs() < 1e-6);
        assert_eq!(out.found[1].at.x, 0.0);
        assert_eq!(
            out.objects
                .iter()
                .find(|o| o.label == "person")
                .unwrap()
                .count,
            2
        );
        assert_eq!(
            out.objects
                .iter()
                .find(|o| o.label == "motorcycle")
                .unwrap()
                .count,
            1
        );
        let mut limit = scoring();
        limit.max = 1;
        assert_eq!(
            objects(&spec, &logits, &boxes, &limit).unwrap().found.len(),
            1
        );
        limit.threshold = 0.9999;
        assert!(
            objects(&spec, &logits, &boxes, &limit)
                .unwrap()
                .found
                .is_empty()
        );
    }

    #[test]
    fn damaged_output_is_refused_instead_of_erasing_a_previous_result() {
        let mut spec = spec();
        spec.queries = 1;
        let mut logits = vec![0.0; 80];
        assert!(objects(&spec, &logits, &[0.0; 3], &scoring()).is_err());
        logits[0] = f32::NAN;
        assert!(objects(&spec, &logits, &[0.5; 4], &scoring()).is_err());
    }

    #[test]
    fn the_named_output_shapes_must_match_the_configured_labels_and_queries() {
        let spec = spec();
        assert!(check_shapes(&spec, &[-1, 3, -1, -1], &[-1, 300, 80], &[-1, 300, 4]).is_ok());
        assert!(check_shapes(&spec, &[1, 3, 640, 640], &[1, 300, 81], &[1, 300, 4]).is_err());
        assert!(check_shapes(&spec, &[1, 640, 640, 3], &[1, 300, 80], &[1, 300, 4]).is_err());
    }
}
