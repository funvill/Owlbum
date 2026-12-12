use image::{Rgb, RgbImage};

use super::*;
use crate::album::OpenOptions;
use crate::scan::analysis::analyse;

/// The colour keyword of a generated picture, through the scan's own
/// analysis.
fn word(img: &RgbImage) -> Option<&'static str> {
    let a = analyse(img, None);
    word_of(&<[u8; 27]>::try_from(a.colour_grid).unwrap())
}

fn solid(rgb: [u8; 3]) -> RgbImage {
    RgbImage::from_pixel(120, 90, Rgb(rgb))
}

#[test]
fn names_plain_colours() {
    let cases: [([u8; 3], &str); 16] = [
        ([220, 30, 30], "red"),
        ([120, 10, 20], "red"),
        ([250, 140, 20], "orange"),
        ([240, 220, 40], "yellow"),
        ([40, 160, 60], "green"),
        ([40, 90, 200], "blue"),
        ([120, 170, 230], "blue"),
        ([40, 190, 200], "blue"),
        ([120, 50, 170], "purple"),
        ([230, 90, 170], "pink"),
        ([250, 200, 210], "pink"),
        ([110, 70, 35], "brown"),
        ([10, 10, 12], "black"),
        ([245, 245, 245], "white"),
        ([128, 128, 128], "grey"),
        ([140, 135, 130], "grey"),
    ];
    for (rgb, name) in cases {
        assert_eq!(name_of(rgb), name, "{rgb:?}");
    }
}

#[test]
fn a_solid_picture_is_its_colour() {
    assert_eq!(word(&solid([30, 80, 210])), Some("blue"));
    assert_eq!(word(&solid([40, 150, 50])), Some("green"));
    assert_eq!(word(&solid([12, 12, 12])), Some("black"));
}

#[test]
fn a_picture_mostly_of_one_colour_is_that_colour() {
    // Sky over the top two thirds, sand below.
    let img = RgbImage::from_fn(120, 90, |_, y| {
        Rgb(if y < 60 {
            [90, 150, 230]
        } else {
            [210, 190, 140]
        })
    });
    assert_eq!(word(&img), Some("blue"));
}

#[test]
fn a_mixed_picture_has_no_colour_word() {
    // Halves: red and blue, three cells each side and the middle column
    // split; no name reaches two thirds.
    let halves = RgbImage::from_fn(120, 90, |x, _| {
        Rgb(if x < 60 { [220, 30, 30] } else { [30, 60, 220] })
    });
    assert_eq!(word(&halves), None);
    // Three bands: green, yellow, blue.
    let bands = RgbImage::from_fn(120, 90, |_, y| {
        Rgb(match y / 30 {
            0 => [40, 160, 60],
            1 => [240, 220, 40],
            _ => [30, 60, 220],
        })
    });
    assert_eq!(word(&bands), None);
}

#[test]
fn reads_the_analysis_json() {
    assert_eq!(word_of_analysis(None), None);
    assert_eq!(word_of_analysis(Some("{}")), None);
    let a = analyse(&solid([250, 140, 20]), None).to_json();
    assert_eq!(word_of_analysis(Some(&a)), Some("orange"));
}

/// The album comes first so it closes before the folder goes.
struct Fixture {
    album: Album,
    _tmp: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let album = Album::open(tmp.path(), &OpenOptions::default()).unwrap();
    Fixture { album, _tmp: tmp }
}

fn labels(album: &Album) -> Vec<(String, i64)> {
    album
        .db()
        .read(|c| {
            let mut st = c
                .prepare("SELECT label, photo_id FROM photo_labels ORDER BY photo_id")
                .unwrap();
            Ok(st
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect())
        })
        .unwrap()
}

fn search(album: &Album, word: &str) -> Vec<i64> {
    let word = word.to_owned();
    album
        .db()
        .read(move |c| {
            let mut st = c
                .prepare("SELECT rowid FROM search WHERE search MATCH ?1")
                .unwrap();
            Ok(st
                .query_map([word], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect())
        })
        .unwrap()
}

#[test]
fn backfill_gives_existing_photos_their_word_once() {
    let f = fixture();
    let blue = analyse(&solid([30, 80, 210]), None).to_json();
    let mixed = analyse(
        &RgbImage::from_fn(120, 90, |x, _| {
            Rgb(if x < 60 { [220, 30, 30] } else { [30, 60, 220] })
        }),
        None,
    )
    .to_json();
    let ids: Vec<i64> = f
        .album
        .write_photos(move |tx, touched| {
            let mut ids = Vec::new();
            for (i, analysis) in [Some(blue), Some(mixed), None].into_iter().enumerate() {
                tx.execute(
                    "INSERT INTO photos (rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                         kind, format, width, height, scan_version, analysis)
                     VALUES (?1, '', ?1, 1, 1, 'fk', 'tk', 'image', 'jpeg', 4, 3, 1, ?2)",
                    params![format!("p{i}.jpg"), analysis],
                )
                .unwrap();
                let id = tx.last_insert_rowid();
                crate::album::search::reindex(tx, id)?;
                touched.photo(id);
                ids.push(id);
            }
            Ok(ids)
        })
        .unwrap();
    assert_eq!(backfill(&f.album).unwrap(), 1);
    assert_eq!(labels(&f.album), vec![("blue".to_owned(), ids[0])]);
    assert_eq!(search(&f.album, "blue"), vec![ids[0]]);
    // Once: a label taken away (by a later relabel, say) is not put back.
    f.album
        .db()
        .write(|tx| {
            tx.execute("DELETE FROM photo_labels", []).unwrap();
            Ok(())
        })
        .unwrap();
    assert_eq!(backfill(&f.album).unwrap(), 0);
    assert!(labels(&f.album).is_empty());
}

#[test]
fn refresh_changes_only_the_colour_word() {
    let f = fixture();
    let blue = analyse(&solid([30, 80, 210]), None).to_json();
    let id: i64 = f
        .album
        .write_photos(move |tx, touched| {
            tx.execute(
                "INSERT INTO photos (rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                     kind, format, width, height, scan_version, analysis)
                 VALUES ('a.jpg', '', 'a.jpg', 1, 1, 'fk', 'tk', 'image', 'jpeg', 4, 3, 1, ?1)",
                [blue],
            )
            .unwrap();
            let id = tx.last_insert_rowid();
            // A stale colour word and a model's keyword.
            tx.execute_batch(&format!(
                "INSERT INTO photo_labels (kind, label, photo_id, tagger) VALUES ('keyword', 'red', {id}, 'colour'), ('keyword', 'sky', {id}, 'keywords');"
            ))
            .unwrap();
            refresh(tx, id)?;
            touched.photo(id);
            Ok(id)
        })
        .unwrap();
    let mut got: Vec<String> = labels(&f.album).into_iter().map(|(l, _)| l).collect();
    got.sort();
    assert_eq!(got, ["blue", "sky"]);
    assert!(labels(&f.album).iter().all(|(_, p)| *p == id));
}
