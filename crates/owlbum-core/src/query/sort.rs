//! The five sorts (docs/05-organising.md, "Sorting").
//!
//! Every order is total: the last key is always the name order
//! (`name_rank`, unique per photo), so no two photos compare equal and the
//! same query gives the same order everywhere. Keys are worked out once per
//! photo into a compact vector and sorted there, so no sort compares
//! strings or calls back into the index while it sorts.

use std::cmp::Reverse;

use super::shape::QuerySort;
use crate::index::{IndexView, NO_DATE, Photo};
use crate::organise::facts;

/// The ids of `shown` in the order of `sort`. `view` is the whole album
/// index: "interesting" stretches quality over every analysed photo in
/// it, not over the photos shown. `reversed` turns the sort's own key
/// round (issue 326): photos without a value stay last and ties keep the
/// name order. Main colour has one order.
pub fn order(view: &IndexView<'_>, shown: &[&Photo], sort: QuerySort, reversed: bool) -> Vec<u32> {
    match sort {
        // Effective date, oldest first; undated last.
        QuerySort::Date => by(shown, reversed, |p| (p.date == NO_DATE, p.date)),
        QuerySort::Name => by(shown, reversed, |p| (false, p.name_rank)),
        // Highest first; a photo with no score yet ("–") after every
        // scored one.
        QuerySort::Score => by(shown, reversed, |p| match p.derived.score {
            Some(s) => (false, Reverse(s)),
            None => (true, Reverse(0)),
        }),
        // Analysed first, then most interesting first.
        QuerySort::Interesting => {
            // Quality is worked out once per photo: for the album's range,
            // and kept for the photos shown, which are records of the same
            // slice (a binary search of the sharpness list each time is
            // most of the cost).
            // Both passes are split over the processors: at 100,000 photos
            // they took about 30 ms on one (issue 162).
            let photos = view.photos();
            let sharpness = view.sharpness();
            let quality: Vec<Option<f64>> = par_map(photos, |p| facts::quality(p, sharpness));
            let range = facts::quality_range(quality.iter().flatten().copied());
            let base = photos.as_ptr() as usize;
            by_par(shown, reversed, |p| {
                let at = (std::ptr::from_ref(p) as usize).wrapping_sub(base) / size_of::<Photo>();
                let q = match quality.get(at) {
                    Some(&q) if std::ptr::eq(&photos[at], p) => q,
                    _ => facts::quality(p, sharpness),
                };
                if p.analysis().is_none() {
                    return (true, Reverse(0));
                }
                (
                    false,
                    Reverse(ordered(facts::interesting_of(p, q, range) as f32)),
                )
            })
        }
        // With an average colour first, then bucket, then darkest first.
        QuerySort::Colour => by(shown, false, |p| {
            let avg = p.analysis().and_then(|a| a.avg_colour());
            let (bucket, lightness) = facts::colour(avg);
            (avg.is_none(), (bucket, ordered(lightness)))
        }),
    }
}

/// Sorts `shown` by `key`, then by the name order. A key is whether the
/// photo has no value, which puts it last, and the value.
fn by<K: Ord>(shown: &[&Photo], reversed: bool, key: impl Fn(&Photo) -> (bool, K)) -> Vec<u32> {
    sorted(
        shown.iter().map(|p| (key(p), p.name_rank, p.id)).collect(),
        reversed,
    )
}

/// [`by`] with the keys worked out on several threads, for a key that
/// costs more than a field read.
fn by_par<K: Ord + Send>(
    shown: &[&Photo],
    reversed: bool,
    key: impl Fn(&Photo) -> (bool, K) + Sync,
) -> Vec<u32> {
    sorted(par_map(shown, |p| (key(p), p.name_rank, p.id)), reversed)
}

fn sorted<K: Ord>(mut keyed: Vec<((bool, K), u32, u32)>, reversed: bool) -> Vec<u32> {
    let ties =
        |a: &((bool, K), u32, u32), b: &((bool, K), u32, u32)| a.1.cmp(&b.1).then(a.2.cmp(&b.2));
    if reversed {
        keyed.sort_unstable_by(|a, b| {
            let ((a_none, a_key), (b_none, b_key)) = (&a.0, &b.0);
            a_none
                .cmp(b_none)
                .then_with(|| b_key.cmp(a_key))
                .then_with(|| ties(a, b))
        });
    } else {
        keyed.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| ties(a, b)));
    }
    keyed.into_iter().map(|(_, _, id)| id).collect()
}

/// Below this many items [`par_map`] stays on one thread.
const PAR_ABOVE: usize = 16_384;

/// `f` of every item, in order, split over the processors (at most 8
/// threads) when there are many items.
fn par_map<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(8);
    if items.len() < PAR_ABOVE || threads < 2 {
        return items.iter().map(f).collect();
    }
    let chunk = items.len().div_ceil(threads);
    let f = &f;
    std::thread::scope(|s| {
        let parts: Vec<_> = items
            .chunks(chunk)
            .map(|c| s.spawn(move || c.iter().map(f).collect::<Vec<U>>()))
            .collect();
        parts
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

/// A float as an integer with the same order as [`f32::total_cmp`].
fn ordered(x: f32) -> i32 {
    let bits = x.to_bits() as i32;
    bits ^ ((((bits >> 31) as u32) >> 1) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_keeps_the_float_order() {
        let xs = [-1.5_f32, -0.0, 0.0, 1e-9, 0.5, 1.0, 2.0];
        for w in xs.windows(2) {
            assert!(ordered(w[0]) < ordered(w[1]), "{w:?}");
        }
    }

    /// Times each sort over 100,000 analysed photos (docs/05-organising.md,
    /// "Performance targets": any sort within 30 ms). Run once on a release
    /// build: `cargo test --release -p owlbum-core --lib sort::tests::
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore = "a timing, run by hand on a release build"]
    fn sorts_of_100000_photos() {
        use crate::index::{AlbumIndex, PhotoFacts};
        let facts: Vec<PhotoFacts> = (1..=100_000_i64)
            .map(|i| PhotoFacts {
                id: i,
                rel_dir: format!("d{}", i % 50),
                file_name: format!("IMG_{}.jpg", (i * 7919) % 100_000),
                kind: "image".into(),
                captured_at: Some(format!("2024-06-{:02}T10:00:00", 1 + i % 28)),
                width: 4000,
                height: 3000,
                analysis: (i % 10 != 0).then(|| {
                    format!(
                        r#"{{"sharpness":{},"mean_luma":0.{},"clipped_shadows":0,"clipped_highlights":0,"saliency_x":0.4,"saliency_y":0.6,"avg_colour":[{},{},{}],"colour_grid":[{}]}}"#,
                        i % 997,
                        10 + i % 80,
                        i % 256,
                        (i * 3) % 256,
                        (i * 7) % 256,
                        (0..27).map(|k| ((i + k) % 256).to_string()).collect::<Vec<_>>().join(",")
                    )
                }),
                ..PhotoFacts::default()
            })
            .collect();
        let index = AlbumIndex::empty("");
        index.upsert(&facts);
        index.rescore();
        for sort in [
            QuerySort::Date,
            QuerySort::Name,
            QuerySort::Score,
            QuerySort::Interesting,
            QuerySort::Colour,
        ] {
            let t = std::time::Instant::now();
            let n = index.read(|v| {
                let shown: Vec<&Photo> = v.photos().iter().filter(|p| !p.hidden()).collect();
                order(v, &shown, sort, true).len()
            });
            println!("{sort:?}: {n} photos in {:?}", t.elapsed());
        }
    }
}
