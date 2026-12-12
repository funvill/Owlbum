//! The tagging prototype (docs/07-tagging.md, "Prototype plan"; #52).
//!
//! `cargo run -p owlbum-core --release --example tag_proto -- <models dir>
//! [picture ...]` with `OWLBUM_ORT_DYLIB` naming ONNX Runtime's library.
//! Loads `florence2-base-q8` and `clip-base-q8` from `<models dir>/<id>/`,
//! describes and keywords the fixture lake and harbour pictures (and any
//! pictures given), and prints what came out and how long it took. It never
//! downloads anything.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use owlbum_core::tagging::backend::{Deadline, TagBackend, TagImage, Words};
use owlbum_core::tagging::catalogue::Catalogue;
use owlbum_core::tagging::onnx::{self, OnnxBackend, Pick};
use owlbum_core::tagging::results::{MAX_KEYWORDS, Scoring, dot};

const CLIP: &str = "clip-base-q8";
const FLORENCE: &str = "florence2-base-q8";

fn main() {
    let mut args = std::env::args().skip(1);
    let models = PathBuf::from(args.next().expect("models folder"));
    let mut pictures: Vec<(String, image::RgbImage)> = vec![
        ("lake".into(), owlbum_fixtures::picture::lake(640, 480)),
        (
            "harbour".into(),
            owlbum_fixtures::picture::harbour(640, 480),
        ),
    ];
    for p in args {
        let img = image::open(&p).expect("picture").to_rgb8();
        pictures.push((p, img));
    }
    let threads = onnx::default_threads();
    let mut b = OnnxBackend::new().expect("runtime");
    let cat = Catalogue::real();
    let long = || Deadline::after(Duration::from_secs(600));
    for id in [CLIP, FLORENCE] {
        if !models.join(id).is_dir() {
            println!("{id}: not in {}", models.display());
            continue;
        }
        let t = Instant::now();
        b.load(cat.get(id).unwrap(), &models.join(id), threads, &long())
            .expect("load");
        println!(
            "{id}: loaded in {:.2} s with {threads} threads",
            t.elapsed().as_secs_f32()
        );
    }
    let text = b.text_embedder(CLIP);
    let scoring = Scoring {
        threshold: cat
            .get(CLIP)
            .and_then(|m| m.keyword_threshold)
            .unwrap_or(0.05),
        floor: None,
        max: MAX_KEYWORDS,
        closer: false,
    };
    let seaside = text.as_ref().map(|t| t.embed("seaside", &long()).unwrap());
    for (name, rgb) in &pictures {
        let img = TagImage { rgb, name };
        println!("== {name}");
        if b.is_loaded(CLIP) {
            let t = Instant::now();
            let k = b
                .match_words(CLIP, &Words::Keywords, &scoring, &img, &long())
                .expect("keywords");
            println!(
                "  keywords in {:.3} s, dim {}",
                t.elapsed().as_secs_f32(),
                k.vector.len()
            );
            for kw in &k.keywords {
                println!("    {} {:.3}", kw.label, kw.score);
            }
            if let Some(s) = &seaside {
                println!("  cosine with \"seaside\": {:.3}", dot(s, &k.vector));
            }
        }
        if b.is_loaded(FLORENCE) {
            let t = Instant::now();
            let d = b.describe(FLORENCE, &img, &long()).expect("describe");
            println!("  describe in {:.2} s", t.elapsed().as_secs_f32());
            println!("    {:?}", d.description);
            println!("    {:?}", d.objects);
            for f in &d.found {
                println!("    {} at {:.3?}", f.label, f.at);
            }
            for _ in 0..3 {
                let t = Instant::now();
                let c = b
                    .caption_with(FLORENCE, &img, onnx::SAMPLED, &long())
                    .expect("caption");
                println!("  sampled in {:.2} s: {c}", t.elapsed().as_secs_f32());
            }
            let t = Instant::now();
            let r = b.caption_with(
                FLORENCE,
                &img,
                Pick::Greedy,
                &Deadline::after(Duration::from_millis(500)),
            );
            println!(
                "  a 0.5 s deadline: {r:?} after {:.2} s",
                t.elapsed().as_secs_f32()
            );
        }
    }
}
