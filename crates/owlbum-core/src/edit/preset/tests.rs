use serde_json::json;

use super::*;
use crate::edit::model::{IDENTITY, PhotoEdit, is_identity, same_edit};
use crate::edit::plan::{apply_light, edit_plan, tone_value};

fn by_id(id: &str) -> BuiltinPreset {
    builtin().into_iter().find(|p| p.id == id).unwrap()
}

fn look(p: &BuiltinPreset) -> Look {
    Look {
        colour: p.colour,
        tone: p.tone.clone(),
    }
}

/// An ordinary photo's colours: sky, skin, grass, a red, and a grey ramp.
const SAMPLES: [[f64; 3]; 9] = [
    [0.45, 0.62, 0.85],
    [0.85, 0.65, 0.52],
    [0.30, 0.55, 0.20],
    [0.75, 0.15, 0.12],
    [0.05, 0.05, 0.05],
    [0.25, 0.25, 0.25],
    [0.50, 0.50, 0.50],
    [0.75, 0.75, 0.75],
    [0.95, 0.95, 0.95],
];

fn through(p: &BuiltinPreset) -> Vec<[f64; 3]> {
    let edit = look(p).applied_to(&IDENTITY);
    let plan = edit_plan(400, 300, &edit, false);
    SAMPLES.iter().map(|s| apply_light(&plan, *s)).collect()
}

fn luma(c: [f64; 3]) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn chroma(c: [f64; 3]) -> f64 {
    c.iter().copied().fold(f64::MIN, f64::max) - c.iter().copied().fold(f64::MAX, f64::min)
}

fn mean(v: impl Iterator<Item = f64>) -> f64 {
    let v: Vec<f64> = v.collect();
    v.iter().sum::<f64>() / v.len() as f64
}

/// The spread of the grey ramp's light, darkest to lightest.
fn spread(out: &[[f64; 3]]) -> f64 {
    luma(out[8]) - luma(out[4])
}

#[test]
fn the_built_ins_are_nine_with_unique_ids_and_none_is_identity() {
    let all = builtin();
    let ids: Vec<&str> = all.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "warm", "cool", "punchy", "soft", "vivid", "matte", "bw", "bw_high", "sepia"
        ]
    );
    for p in &all {
        assert!(!is_identity(&look(p).applied_to(&IDENTITY)), "{}", p.id);
    }
}

#[test]
fn each_built_in_reads_back_unchanged() {
    for p in builtin() {
        let v = serde_json::to_value(look(&p)).unwrap();
        let back = parse_look(&v).unwrap();
        let a = look(&p).applied_to(&IDENTITY);
        let b = back.applied_to(&IDENTITY);
        assert!(same_edit(&a, &b), "{}", p.id);
    }
}

#[test]
fn each_built_in_looks_like_its_name() {
    let plain: Vec<[f64; 3]> = SAMPLES.to_vec();
    let warm_bias = |o: &[[f64; 3]]| mean(o.iter().map(|c| c[0] - c[2]));
    let sat = |o: &[[f64; 3]]| mean(o[..4].iter().map(|c| chroma(*c)));

    let warm = through(&by_id("warm"));
    assert!(warm_bias(&warm) > warm_bias(&plain) + 0.03);
    let cool = through(&by_id("cool"));
    assert!(warm_bias(&cool) < warm_bias(&plain) - 0.03);

    let punchy = through(&by_id("punchy"));
    assert!(spread(&punchy) > spread(&plain));
    assert!(sat(&punchy) > sat(&plain));

    let soft = through(&by_id("soft"));
    assert!(spread(&soft) < spread(&plain));
    assert!(luma(soft[5]) > luma(plain[5]), "shadows lifted");

    let vivid = through(&by_id("vivid"));
    assert!(sat(&vivid) > sat(&plain) * 1.3);
    assert!(by_id("vivid").colour.saturation > by_id("punchy").colour.saturation);

    let matte = through(&by_id("matte"));
    assert!(luma(matte[4]) > luma(plain[4]) + 0.04, "blacks lifted");
    assert!(spread(&matte) < spread(&plain));

    for id in ["bw", "bw_high"] {
        for c in through(&by_id(id)) {
            assert!(
                (c[0] - c[1]).abs() < 1e-9 && (c[1] - c[2]).abs() < 1e-9,
                "{id}"
            );
        }
    }
    // The S curve: the quarter tones move apart more than B&W's contrast moves them.
    let mid = |o: &[[f64; 3]]| luma(o[7]) - luma(o[5]);
    assert!(mid(&through(&by_id("bw_high"))) > mid(&through(&by_id("bw"))) + 0.1);

    for c in through(&by_id("sepia")).iter().skip(5) {
        assert!(c[0] >= c[1] && c[1] >= c[2], "sepia is warm: {c:?}");
    }
}

#[test]
fn the_s_curves_and_the_matte_curve() {
    for id in ["punchy", "bw_high"] {
        let t = by_id(id).tone;
        assert!(tone_value(&t, 0.25) < 0.25, "{id}");
        assert!(tone_value(&t, 0.75) > 0.75, "{id}");
    }
    let matte = by_id("matte").tone;
    assert!(tone_value(&matte, 0.0) > 0.05);
}

#[test]
fn applying_keeps_the_geometry() {
    let edit = PhotoEdit {
        rotate: 90,
        flip: true,
        straighten: 3.5,
        crop: crate::edit::CropRect {
            x: 0.1,
            y: 0.2,
            w: 0.5,
            h: 0.6,
        },
        ..IDENTITY
    };
    let out = look(&by_id("sepia")).applied_to(&edit);
    assert_eq!(
        (out.rotate, out.flip, out.straighten, out.crop),
        (90, true, 3.5, edit.crop)
    );
    assert_eq!(out.colour.mono, Mono::Sepia);
}

#[test]
fn a_look_needs_a_colour_object_and_is_clamped() {
    assert!(parse_look(&json!({})).is_none());
    assert!(parse_look(&json!({ "colour": 3 })).is_none());
    assert!(parse_look(&json!({ "colour": {}, "tone": "x" })).is_none());
    let l =
        parse_look(&json!({ "colour": { "warmth": 500 }, "tone": { "exposure": -400 } })).unwrap();
    assert_eq!(l.colour.warmth, 100.0);
    assert_eq!(l.tone.exposure, -100.0);
    assert!(LookInput(json!([])).parse().is_err());
}

#[test]
fn a_stored_list_drops_bad_presets_and_repeated_names() {
    let good = json!({ "name": " Mine ", "colour": { "warmth": 20 }, "tone": {} });
    let stored = json!([
        good,
        { "name": "", "colour": {} },
        { "name": "No colour" },
        { "name": "x".repeat(NAME_MAX + 1), "colour": {} },
        { "name": "MINE", "colour": { "warmth": -20 } },
        7,
        { "name": "Other", "colour": { "saturation": 9 } },
    ]);
    let clean = clean_list(&stored);
    let names: Vec<&str> = clean
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Mine", "Other"]);
    assert_eq!(clean_list(&json!("nope")), json!([]));
    assert!(!valid_list(&stored));
    assert!(valid_list(&clean));
    assert!(!valid_list(
        &json!([good, { "name": "mine", "colour": {} }])
    ));
    let many: Vec<Value> = (0..=OWN_MAX)
        .map(|i| json!({ "name": format!("p{i}"), "colour": {} }))
        .collect();
    assert!(!valid_list(&Value::Array(many)));
}
