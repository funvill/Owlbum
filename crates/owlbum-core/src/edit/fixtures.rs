//! The shared plan fixtures (docs/06-editing-and-file-actions.md, "The test
//! that pins agreement", test 1).
//!
//! `fixtures/edit-plans.json` holds edits, photo sizes and boxes, each with
//! its plan and what `EditedImage` must set. This test fails when the
//! model's output differs from the committed file; the page test
//! (`ui/src/features/edit/EditedImage.test.tsx`) reads the same file. To
//! write the file again after a deliberate change, run this test with
//! `OWLBUM_UPDATE_FIXTURES=1`.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::model::{
    Colour, CropRect, IDENTITY, Levels, Mono, PhotoEdit, Tone, edit_key, parse_stored,
};
use super::plan::{Fit, draw, edit_plan};

fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/edit-plans.json")
}

pub(crate) fn cases() -> Vec<(&'static str, PhotoEdit, (u32, u32))> {
    let crop = CropRect {
        x: 0.1,
        y: 0.05,
        w: 0.8,
        h: 0.9,
    };
    vec![
        ("identity", IDENTITY, (3000, 2000)),
        (
            "rotate 90",
            PhotoEdit {
                rotate: 90,
                ..IDENTITY
            },
            (3000, 2000),
        ),
        (
            "rotate 180",
            PhotoEdit {
                rotate: 180,
                ..IDENTITY
            },
            (3000, 2000),
        ),
        (
            "rotate 270",
            PhotoEdit {
                rotate: 270,
                ..IDENTITY
            },
            (3000, 2000),
        ),
        (
            "flip",
            PhotoEdit {
                flip: true,
                ..IDENTITY
            },
            (3000, 2000),
        ),
        (
            "flip and rotate 90",
            PhotoEdit {
                rotate: 90,
                flip: true,
                ..IDENTITY
            },
            (4032, 3024),
        ),
        (
            "straighten",
            PhotoEdit {
                straighten: -2.5,
                ..IDENTITY
            },
            (3000, 2000),
        ),
        ("crop", PhotoEdit { crop, ..IDENTITY }, (1600, 1200)),
        (
            "everything",
            PhotoEdit {
                rotate: 90,
                flip: false,
                straighten: -2.5,
                crop,
                colour: Colour {
                    brightness: 10.0,
                    contrast: 0.0,
                    saturation: -20.0,
                    warmth: 5.0,
                    ..Colour::NONE
                },
                tone: Tone::NONE,
            },
            (3000, 2000),
        ),
        (
            "colour only",
            PhotoEdit {
                colour: Colour {
                    brightness: 0.0,
                    contrast: 35.0,
                    saturation: 40.0,
                    warmth: -30.0,
                    ..Colour::NONE
                },
                ..IDENTITY
            },
            (512, 341),
        ),
        (
            "tiny crop",
            PhotoEdit {
                crop: CropRect {
                    x: 0.99,
                    y: 0.0,
                    w: 0.01,
                    h: 0.01,
                },
                ..IDENTITY
            },
            (120, 80),
        ),
    ]
    .into_iter()
    .chain(tone_cases())
    .collect()
}

/// The fixtures issue 252 added: tone, tint and mono.
fn tone_cases() -> Vec<(&'static str, PhotoEdit, (u32, u32))> {
    let tone = |t: Tone| PhotoEdit {
        tone: t,
        ..IDENTITY
    };
    let colour = |c: Colour| PhotoEdit {
        colour: c,
        ..IDENTITY
    };
    vec![
        (
            "exposure",
            tone(Tone {
                exposure: 50.0,
                ..Tone::NONE
            }),
            (3000, 2000),
        ),
        (
            "curve",
            tone(Tone {
                curve: vec![[0.0, 0.05], [0.25, 0.18], [0.75, 0.85], [1.0, 0.97]],
                ..Tone::NONE
            }),
            (3000, 2000),
        ),
        (
            "levels",
            tone(Tone {
                levels: Levels {
                    black: 0.1,
                    white: 0.9,
                    gamma: 1.4,
                },
                ..Tone::NONE
            }),
            (1600, 1200),
        ),
        (
            "light sliders",
            tone(Tone {
                exposure: -20.0,
                highlights: -60.0,
                shadows: 45.0,
                whites: 20.0,
                blacks: -15.0,
                ..Tone::NONE
            }),
            (3000, 2000),
        ),
        (
            "tint",
            colour(Colour {
                tint: 40.0,
                ..Colour::NONE
            }),
            (512, 341),
        ),
        (
            "black and white",
            colour(Colour {
                contrast: 20.0,
                mono: Mono::Bw,
                ..Colour::NONE
            }),
            (3000, 2000),
        ),
        (
            "sepia with tone and crop",
            PhotoEdit {
                rotate: 90,
                crop: CropRect {
                    x: 0.1,
                    y: 0.05,
                    w: 0.8,
                    h: 0.9,
                },
                colour: Colour {
                    warmth: 10.0,
                    tint: -15.0,
                    mono: Mono::Sepia,
                    ..Colour::NONE
                },
                tone: Tone {
                    exposure: 15.0,
                    shadows: 30.0,
                    curve: vec![[0.3, 0.25], [0.7, 0.78]],
                    ..Tone::NONE
                },
                ..IDENTITY
            },
            (3000, 2000),
        ),
    ]
}

fn build() -> Value {
    let boxes = [(200.0, 200.0), (640.0, 360.0)];
    let mut out = Vec::new();
    for (name, edit, (w, h)) in cases() {
        let plan = edit_plan(w, h, &edit, false);
        for (bw, bh) in boxes {
            for (fit, fit_name) in [(Fit::Contain, "contain"), (Fit::Cover, "cover")] {
                let d = draw(&plan, bw, bh, fit);
                out.push(json!({
                    "name": name,
                    "edit": edit,
                    "photo": { "w": w, "h": h },
                    "box": { "w": bw, "h": bh },
                    "fit": fit_name,
                    "plan": plan,
                    "expect": {
                        "outer_w": d.outer_w,
                        "outer_h": d.outer_h,
                        "width": d.img_w,
                        "height": d.img_h,
                        "transform": d.transform,
                        "filter": d.filter,
                        "tone": d.tone,
                    },
                }));
            }
        }
    }
    Value::Array(out)
}

#[test]
fn the_shared_plan_fixtures_match_the_model() {
    let want = build();
    let text = serde_json::to_string_pretty(&want).unwrap() + "\n";
    if std::env::var_os("OWLBUM_UPDATE_FIXTURES").is_some() {
        std::fs::create_dir_all(path().parent().unwrap()).unwrap();
        std::fs::write(path(), &text).unwrap();
        return;
    }
    // Compared as text: serde_json does not read every float back exactly.
    let have = std::fs::read_to_string(path())
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        have == text,
        "fixtures/edit-plans.json differs from the model; run this test with OWLBUM_UPDATE_FIXTURES=1 after a deliberate change"
    );
}

/// The keys and filters the fixtures had before issue 252: an edit with
/// tint, mono and tone at their defaults keeps them, so no thumbnail is
/// made again.
#[test]
fn edits_without_the_new_fields_keep_their_keys_and_filters() {
    let before = [
        ("identity", "9ds1ev", None),
        ("rotate 90", "1l0wtmc", None),
        ("rotate 180", "17csb0c", None),
        ("rotate 270", "tcyb5u", None),
        ("flip", "12atx7w", None),
        ("flip and rotate 90", "1dbu0sv", None),
        ("straighten", "59k9ur", None),
        ("crop", "ecqgqq", None),
        (
            "everything",
            "1pcre6w",
            Some(
                "0.848839 0.144113 0.014548 0 0.0403 0.04252 0.94304 0.01444 0 0.04 0.042201 0.141967 0.808332 0 0.0397 0 0 0 1 0",
            ),
        ),
        (
            "colour only",
            "z4xt13",
            Some(
                "1.695312 -0.368829 -0.037234 0 -0.167125 -0.114804 1.503792 -0.038988 0 -0.175 -0.11997 -0.403587 1.934308 0 -0.182875 0 0 0 1 0",
            ),
        ),
        ("tiny crop", "1jpt887", None),
    ];
    let all = cases();
    for (name, key, filter) in before {
        let (_, edit, (w, h)) = all.iter().find(|c| c.0 == name).unwrap();
        let plan = edit_plan(*w, *h, edit, false);
        assert_eq!(plan.key, key, "{name}");
        assert_eq!(plan.tone, None, "{name}");
        let d = draw(&plan, 200.0, 200.0, Fit::Contain);
        assert_eq!(d.filter.as_deref(), filter, "{name}");
        assert_eq!(d.tone, None, "{name}");
    }
    // A stored edit from 0.2.1, without the new fields, reads back with
    // the same key.
    let old = r#"{"rotate":90,"flip":false,"straighten":-2.5,"crop":{"x":0.1,"y":0.05,"w":0.8,"h":0.9},"colour":{"brightness":10,"contrast":0,"saturation":-20,"warmth":5}}"#;
    assert_eq!(edit_key(&parse_stored(old).unwrap()), "1pcre6w");
}
