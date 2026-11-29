use std::num::NonZeroU32;

use super::*;
use crate::index::PhotoFacts;
use crate::index::record::build;

const S: [f32; 5] = [10.0, 20.0, 30.0, 40.0, 50.0];

/// The album the tests score against: sharpness `S`, subject sharpness
/// 100 to 500, one size.
fn st() -> Stats {
    Stats {
        sharpness: S.to_vec(),
        subject: vec![100.0, 200.0, 300.0, 400.0, 500.0],
        size: None,
    }
}

/// `json` with the measures of scan version 5 added.
fn with_more(json: &str, subject: f32, noise: f32, range: f32, sat: f32) -> String {
    format!(
        r#"{},"subject_sharpness":{subject},"noise":{noise},"tonal_range":{range},"saturation":{sat}}}"#,
        &json[..json.len() - 1]
    )
}

/// [`plain`] read by scan version 5.
fn measured(subject: f32, noise: f32, range: f32, sat: f32) -> PhotoFacts {
    PhotoFacts {
        analysis: Some(with_more(
            &analysis(30.0, 0.48, 0.0, 0.0, 0.5, 0.5),
            subject,
            noise,
            range,
            sat,
        )),
        ..plain()
    }
}

fn analysis(sharp: f32, luma: f32, shadows: f32, highlights: f32, sx: f32, sy: f32) -> String {
    format!(
        r#"{{"sharpness":{sharp},"mean_luma":{luma},"clipped_shadows":{shadows},"clipped_highlights":{highlights},"saliency_x":{sx},"saliency_y":{sy}}}"#
    )
}

fn photo(changes: PhotoFacts) -> Photo {
    build(&PhotoFacts { id: 1, ..changes }, 0).unwrap()
}

/// A centred, well-exposed, unclipped photo with no grid, sharpness 30.
fn plain() -> PhotoFacts {
    PhotoFacts {
        analysis: Some(analysis(30.0, 0.48, 0.0, 0.0, 0.5, 0.5)),
        ..sized()
    }
}

/// A 4000 × 3000 image, not analysed.
fn sized() -> PhotoFacts {
    PhotoFacts {
        kind: "image".into(),
        width: 4000,
        height: 3000,
        ..PhotoFacts::default()
    }
}

fn lines(p: &Photo) -> Vec<(String, String, i32)> {
    breakdown(p, &st())
        .lines
        .into_iter()
        .map(|l| (l.label, l.why, l.points))
        .collect()
}

fn line(p: &Photo, label: &str) -> Option<(String, i32)> {
    line_in(p, label, &st())
}

fn line_in(p: &Photo, label: &str, stats: &Stats) -> Option<(String, i32)> {
    breakdown(p, stats)
        .lines
        .into_iter()
        .find(|l| l.label == label)
        .map(|l| (l.why, l.points))
}

#[test]
fn the_percentile_counts_values_strictly_below() {
    assert_eq!(percentile(&[], 5.0), 0.5);
    assert_eq!(percentile(&[5.0], 5.0), 0.5);
    assert_eq!(percentile(&[10.0, 20.0], 10.0), 0.0);
    assert_eq!(percentile(&[10.0, 20.0], 20.0), 1.0);
    assert_eq!(percentile(&S, 30.0), 0.5);
    assert_eq!(
        percentile(&[10.0, 10.0, 10.0], 10.0),
        0.0,
        "ties are not below"
    );
}

#[test]
fn a_plain_photo_has_focus_exposure_and_size() {
    let p = photo(plain());
    assert_eq!(
        lines(&p),
        [
            // 20 × 0.5.
            (
                "Focus".into(),
                "the whole frame is sharper than 50 % of this album".into(),
                10
            ),
            ("Exposure".into(), "well exposed".into(), 20),
            // One size in the album: t = 1; u = log2(40) / log2(80) =
            // 0.842; 15 × 1.842 / 2 − 5 = 8.8.
            ("Size".into(), "12 megapixels".into(), 9),
        ]
    );
    let b = breakdown(&p, &st());
    assert_eq!(b.total, 39);
    assert!(b.analysed);
    assert!(b.remeasure, "read by an older scan");
    assert_eq!(score(&p, &st()), Some(39));
}

#[test]
fn a_photo_read_by_scan_5_has_the_new_lines() {
    let p = photo(measured(400.0, 5.0, 0.8, 0.4));
    let b = breakdown(&p, &st());
    assert!(!b.remeasure);
    assert_eq!(
        b.lines
            .iter()
            .map(|l| (l.label.as_str(), l.why.as_str(), l.points))
            .collect::<Vec<_>>(),
        [
            (
                "Focus",
                "the whole frame is sharper than 50 % of this album",
                10
            ),
            (
                "Subject focus",
                "its sharpest part is sharper than 75 % of this album",
                15
            ),
            ("Exposure", "well exposed", 20),
            ("Contrast", "a full range of tones", 5),
            ("Noise", "grainy in smooth areas", -10),
            ("Saturation", "vivid colours", 5),
            ("Size", "12 megapixels", 9),
        ]
    );
    assert_eq!(b.total, 54);
    assert_eq!(score(&p, &st()), Some(54));
}

#[test]
fn subject_focus_is_a_percentile_of_the_albums_own_list() {
    let at = |subject: f32| line(&photo(measured(subject, 0.0, 0.55, 0.0)), "Subject focus");
    assert_eq!(at(100.0), None, "the softest: 0");
    assert_eq!(
        at(300.0),
        Some((
            "its sharpest part is sharper than 50 % of this album".into(),
            10
        ))
    );
    assert_eq!(at(9000.0).unwrap().1, 20);
}

#[test]
fn contrast_runs_from_flat_to_a_full_range() {
    let at = |range: f32| line(&photo(measured(300.0, 0.0, range, 0.0)), "Contrast");
    assert_eq!(
        at(0.3),
        Some(("flat, few tones between dark and light".into(), -5))
    );
    assert_eq!(at(0.1).unwrap().1, -5);
    // 0.5 is kept as 128 / 255: 10 × 0.404 − 5 = −0.96.
    assert_eq!(at(0.5), Some(("some range of tones".into(), -1)));
    assert_eq!(at(0.55), None, "the middle is worth 0");
    assert_eq!(at(1.0), Some(("a full range of tones".into(), 5)));
}

#[test]
fn noise_costs_up_to_ten() {
    let at = |noise: f32| line(&photo(measured(300.0, noise, 0.55, 0.0)), "Noise");
    assert_eq!(at(1.5), None);
    // −10 × 0.7 / 3.5 = −2.
    assert_eq!(at(2.2), Some(("a little grain in smooth areas".into(), -2)));
    assert_eq!(at(3.3), Some(("grainy in smooth areas".into(), -5)));
    assert_eq!(at(20.0).unwrap().1, -10);
}

#[test]
fn saturation_adds_up_to_five() {
    let at = |sat: f32| line(&photo(measured(300.0, 0.0, 0.55, sat)), "Saturation");
    assert_eq!(at(0.1), None, "grey or nearly");
    // 5 × 0.1 / 0.3 = 1.67.
    assert_eq!(at(0.2), Some(("muted colours".into(), 2)));
    assert_eq!(at(0.4), Some(("vivid colours".into(), 5)));
}

/// A `w × h` image, as `plain` otherwise.
fn of_size(w: i64, h: i64) -> Photo {
    photo(PhotoFacts {
        width: w,
        height: h,
        ..plain()
    })
}

#[test]
fn size_is_graded_against_the_albums_own_range() {
    // A phone at 12 MP and a camera at 45 MP in one album.
    let mixed = Stats {
        size: Some((12.0, 45.0)),
        ..st()
    };
    let size = |w, h| line_in(&of_size(w, h), "Size", &mixed);
    // t = 0, u = 0.842: 15 × 0.421 − 5 = 1.3.
    assert_eq!(
        size(4000, 3000),
        Some(("12 megapixels, small for this album".into(), 1))
    );
    // t = ln 2 / ln 3.75 = 0.524, u = 1: 6.4.
    assert_eq!(size(6000, 4000), Some(("24 megapixels".into(), 6)));
    assert_eq!(
        size(9000, 5000),
        Some(("45 megapixels, large for this album".into(), 10))
    );
    // A small crop scores below zero: t = 0, u = 0.117: −4.1.
    assert_eq!(
        size(1000, 500),
        Some(("0.5 megapixels, small for this album".into(), -4))
    );
    // The same 12 MP photo in an album of phone pictures scores high.
    let phone = Stats {
        size: Some((12.0, 12.0)),
        ..st()
    };
    assert_eq!(
        line_in(&of_size(4000, 3000), "Size", &phone),
        Some(("12 megapixels".into(), 9))
    );
}

#[test]
fn size_is_a_smooth_curve_not_steps() {
    let mixed = Stats {
        size: Some((2.0, 45.0)),
        ..st()
    };
    let points: Vec<i32> = (1..=120)
        .map(|half_mp| {
            let p = of_size(i64::from(half_mp) * 500, 1000);
            line_in(&p, "Size", &mixed).map_or(0, |(_, n)| n)
        })
        .collect();
    assert_eq!(points[0], -4, "0.5 MP");
    assert_eq!(*points.last().unwrap(), 10, "60 MP");
    for pair in points.windows(2) {
        assert!(pair[1] >= pair[0] && pair[1] - pair[0] <= 1, "{points:?}");
    }
    // It spreads: many different values between the ends.
    let mut distinct = points.clone();
    distinct.dedup();
    assert!(distinct.len() >= 14, "{distinct:?}");
}

#[test]
fn the_stats_cover_the_album() {
    let mut photos: Vec<Photo> = (1..=20).map(|n| of_size(n * 1000, 1000)).collect();
    photos.push(photo(PhotoFacts {
        kind: "video".into(),
        width: 100_000,
        height: 1000,
        ..plain()
    }));
    photos.push(of_size(0, 0));
    photos.push(photo(measured(250.0, 0.0, 0.5, 0.0)));
    let s = Stats::of(&photos);
    assert_eq!(s.sharpness.len(), 23, "every analysed photo");
    assert_eq!(s.subject, [250.0], "only photos read by scan 5");
    // 21 sizes (1 to 20 MP and a 12 MP one); the video and the unknown
    // size are left out. The 5th percentile is the 2nd, the 95th the 20th.
    assert_eq!(s.size, Some((2.0, 19.0)));
    assert_eq!(Stats::of(&[]).size, None);
}

#[test]
fn exposure_says_dark_or_bright() {
    let dark = photo(PhotoFacts {
        analysis: Some(analysis(30.0, 0.25, 0.0, 0.0, 0.5, 0.5)),
        ..plain()
    });
    // 20 × (1 − 0.23 × 2.2) = 9.88.
    assert_eq!(
        line(&dark, "Exposure"),
        Some(("on the dark side".into(), 10))
    );
    let bright = photo(PhotoFacts {
        analysis: Some(analysis(30.0, 0.7, 0.0, 0.0, 0.5, 0.5)),
        ..plain()
    });
    // 20 × (1 − 0.22 × 2.2) = 10.32.
    assert_eq!(
        line(&bright, "Exposure"),
        Some(("on the bright side".into(), 10))
    );
    let black = photo(PhotoFacts {
        analysis: Some(analysis(30.0, 0.0, 0.0, 0.0, 0.5, 0.5)),
        ..plain()
    });
    assert_eq!(line(&black, "Exposure"), None, "a line worth 0 is left out");
}

#[test]
fn clipping_names_each_share_above_half_a_percent() {
    let p = photo(PhotoFacts {
        analysis: Some(analysis(30.0, 0.48, 0.03, 0.05, 0.5, 0.5)),
        ..plain()
    });
    // −15 × (0.08 − 0.02) / 0.1 = −9.
    assert_eq!(
        line(&p, "Clipping"),
        Some(("5 % blown to white, 3 % crushed to black".into(), -9))
    );
    let p = photo(PhotoFacts {
        analysis: Some(analysis(30.0, 0.48, 0.004, 0.2, 0.5, 0.5)),
        ..plain()
    });
    assert_eq!(
        line(&p, "Clipping"),
        Some(("20 % blown to white".into(), -15))
    );
    let p = photo(PhotoFacts {
        analysis: Some(analysis(30.0, 0.48, 0.0, 0.02, 0.5, 0.5)),
        ..plain()
    });
    assert_eq!(line(&p, "Clipping"), None, "only above 0.02");
}

#[test]
fn colour_variety_and_composition() {
    // Five black cells and four white ones: far apart, so the full 10.
    let mut grid = vec![0_u8; 15];
    grid.extend([255_u8; 12]);
    let json = analysis(30.0, 0.48, 0.0, 0.0, 0.5 + 1.0 / 6.0, 0.5 + 1.0 / 6.0);
    let json = format!("{},\"colour_grid\":{:?}}}", &json[..json.len() - 1], grid);
    let p = photo(PhotoFacts {
        analysis: Some(json),
        ..plain()
    });
    assert_eq!(
        line(&p, "Colour variety"),
        Some(("many colours across the frame".into(), 10))
    );
    assert_eq!(
        line(&p, "Composition"),
        Some(("subject near a third, not dead centre".into(), 5))
    );
    // One colour everywhere: no variety. Dead centre: no composition.
    let p = photo(plain());
    assert_eq!(line(&p, "Colour variety"), None);
    assert_eq!(line(&p, "Composition"), None);
}

#[test]
fn people_size_star_hidden_and_nudges() {
    let p = photo(PhotoFacts {
        people: 1,
        width: 3000,
        height: 2000,
        star: true,
        score_adjust: 2,
        ..plain()
    });
    assert_eq!(line(&p, "People"), Some(("1 person tagged".into(), 5)));
    // t = 1, u = log2(20) / log2(80) = 0.684: 7.6.
    assert_eq!(line(&p, "Size"), Some(("6.0 megapixels".into(), 8)));
    assert_eq!(line(&p, "Star"), Some(("starred".into(), 50)));
    assert_eq!(
        line(&p, "Your nudges"),
        Some(("Up pressed 2 times more".into(), 2))
    );
    let p = photo(PhotoFacts {
        people: 3,
        hidden: true,
        score_adjust: -1,
        ..plain()
    });
    assert_eq!(line(&p, "People"), Some(("3 people tagged".into(), 10)));
    assert_eq!(line(&p, "Hidden"), Some(("hidden".into(), -50)));
    assert_eq!(
        line(&p, "Your nudges"),
        Some(("Down pressed 1 time more".into(), -1))
    );
}

#[test]
fn a_burst_member_loses_ten_and_its_keeper_gains_five() {
    let mut p = photo(plain());
    p.derived.burst = NonZeroU32::new(1);
    p.derived.keeper = false;
    assert_eq!(
        line(&p, "Burst"),
        Some(("a similar shot in this burst is better".into(), -10))
    );
    p.derived.keeper = true;
    assert_eq!(
        line(&p, "Burst"),
        Some(("the best shot of its burst".into(), 5))
    );
    p.derived.burst = None;
    assert_eq!(line(&p, "Burst"), None);
}

#[test]
fn a_video_has_no_size_line() {
    let p = photo(PhotoFacts {
        kind: "video".into(),
        ..plain()
    });
    assert_eq!(p.kind, crate::index::Kind::Video);
    assert_eq!(line(&p, "Size"), None);
    assert!(line(&p, "Focus").is_some(), "scored from its poster frame");
}

#[test]
fn a_photo_not_analysed_has_only_the_plain_lines_and_no_tile_score() {
    for json in [None, Some("{}".to_owned())] {
        let p = photo(PhotoFacts {
            analysis: json,
            star: true,
            ..sized()
        });
        assert_eq!(score(&p, &st()), None, "its tile shows –");
        let b = breakdown(&p, &st());
        assert!(!b.analysed);
        assert!(!b.remeasure);
        assert_eq!(
            b.lines.iter().map(|l| l.label.as_str()).collect::<Vec<_>>(),
            ["Size", "Star"]
        );
        assert_eq!(b.total, 59);
    }
}

#[test]
fn megapixel_wording() {
    assert_eq!(text::score::megapixels(9.94), "9.9 megapixels");
    assert_eq!(text::score::megapixels(10.0), "10 megapixels");
    assert_eq!(text::score::megapixels(24.3), "24 megapixels");
}
