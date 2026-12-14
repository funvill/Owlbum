//! How results are derived from a model's raw output (docs/07-tagging.md,
//! "How results are derived"): caption cleaning, object counting, keyword
//! scoring and vector checks. Pure functions, shared by every backend.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::regions::{Found, Rect};

/// The most keywords a photo keeps.
pub const MAX_KEYWORDS: usize = 12;
/// CLIP's logit scale, for the keyword softmax.
pub const LOGIT_SCALE: f32 = 100.0;

/// An object label and how many times it was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ObjectCount {
    pub label: String,
    pub count: u32,
}

/// A keyword and its share of the softmax.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeywordScore {
    pub label: String,
    pub score: f32,
}

/// What a describe run gives for one picture.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Described {
    /// The cleaned caption; None when it came out empty.
    pub description: Option<String>,
    pub objects: Vec<ObjectCount>,
    /// Where the objects are, as far as the model said.
    pub found: Vec<Found>,
}

/// What a classify run gives for one picture.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Classified {
    pub keywords: Vec<KeywordScore>,
    /// Look closer: for each label that scored better there, the part of
    /// the picture the model was surest about.
    pub parts: Vec<Found>,
}

/// What a keywords run gives for one picture.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Keyworded {
    pub keywords: Vec<KeywordScore>,
    /// Unit length, the model's `dim` numbers.
    pub vector: Vec<f32>,
}

/// Removes a `<…>` tag wherever one appears.
fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        match rest[start..].find('>') {
            Some(end) => {
                out.push_str(&rest[..start]);
                rest = &rest[start + end + 1..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

/// A Florence-2 caption made fit to store: special tokens and every other
/// tag removed, white space trimmed. None when nothing is left.
pub fn clean_caption(raw: &str) -> Option<String> {
    let text = strip_tags(raw);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// The objects of a Florence-2 `<OD>` answer, in its order: a label before
/// each run of four `<loc_N>` tokens (a run with no text repeats the
/// previous label), lower case and trimmed, with the run's numbers.
fn located(raw: &str) -> Vec<(String, [u32; 4])> {
    let text = raw
        .replace("<s>", "")
        .replace("</s>", "")
        .replace("<pad>", "");
    let mut out: Vec<(String, [u32; 4])> = Vec::new();
    let mut pending = String::new();
    let mut locs: Vec<u32> = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<loc_")
            && let Some(end) = after.find('>')
            && !after[..end].is_empty()
            && after[..end].bytes().all(|b| b.is_ascii_digit())
        {
            locs.push(after[..end].parse().unwrap_or(u32::MAX));
            rest = &after[end + 1..];
            if let Ok(at) = <[u32; 4]>::try_from(locs.as_slice()) {
                let label = if pending.trim().is_empty() {
                    out.last().map(|(l, _)| l.clone()).unwrap_or_default()
                } else {
                    pending.trim().to_lowercase()
                };
                out.push((label, at));
                pending.clear();
                locs.clear();
            }
            continue;
        }
        if !locs.is_empty() {
            // An unfinished run of locations does not make a match.
            locs.clear();
            pending.clear();
        }
        let ch = rest.chars().next().unwrap_or(' ');
        if ch == '<' {
            pending.clear();
        } else {
            pending.push(ch);
        }
        rest = &rest[ch.len_utf8()..];
    }
    out.retain(|(l, _)| !l.is_empty());
    out
}

/// Where the objects of a Florence-2 `<OD>` answer are. Its numbers are
/// left, top, right and bottom in thousandths of the picture, each the
/// middle of its step. A box with no size is left out.
pub fn found_objects(raw: &str) -> Vec<Found> {
    let at = |n: u32| (f64::from(n) + 0.5) / 1000.0;
    located(raw)
        .into_iter()
        .filter_map(|(label, [left, top, right, bottom])| {
            Some(Found {
                label,
                score: None,
                at: Rect::between((at(left), at(top)), (at(right), at(bottom)))?,
                kind: crate::regions::Kind::Object,
                likeness: None,
            })
        })
        .collect()
}

/// The labels of a Florence-2 `<OD>` answer, counted: sorted by count
/// descending then label.
pub fn count_objects(raw: &str) -> Vec<ObjectCount> {
    let found = located(raw);
    object_counts(found.iter().map(|(label, _)| label.as_str()))
}

/// Count located labels, with the most frequent first.
pub(crate) fn object_counts<'a>(labels: impl IntoIterator<Item = &'a str>) -> Vec<ObjectCount> {
    let mut counts: std::collections::BTreeMap<&str, u32> = Default::default();
    for label in labels {
        *counts.entry(label).or_default() += 1;
    }
    let mut out: Vec<ObjectCount> = counts
        .into_iter()
        .map(|(label, count)| ObjectCount {
            label: label.to_owned(),
            count,
        })
        .collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
    out
}

/// `x` scaled to unit length; a zero length is treated as 1.
pub fn unit(mut x: Vec<f32>) -> Vec<f32> {
    let len = x.iter().map(|v| v * v).sum::<f32>().sqrt();
    let len = if len == 0.0 { 1.0 } else { len };
    for v in &mut x {
        *v /= len;
    }
    x
}

/// The dot product of two vectors of the same length.
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The keywords of a picture whose unit vector is `v`, against the unit
/// vectors of the vocabulary's prompts (`vocab[i]` for `words[i]`).
pub fn keywords(
    v: &[f32],
    vocab: &[Vec<f32>],
    words: &[&str],
    threshold: f32,
) -> Vec<KeywordScore> {
    matches(
        v,
        vocab,
        words,
        &Scoring {
            threshold,
            floor: None,
            max: MAX_KEYWORDS,
            closer: false,
        },
    )
}

/// How a tagger keeps labels: the smallest softmax share, the smallest
/// cosine (none: any), and the most labels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scoring {
    pub threshold: f32,
    pub floor: Option<f32>,
    pub max: usize,
    /// Classify: Look closer (issue 310), the model also sees parts of the
    /// photo and each label keeps its best score.
    pub closer: bool,
}

/// The labels of a picture whose unit vector is `v`, against the unit
/// vectors of a word list (`vocab[i]` for `labels[i]`): softmax shares
/// with CLIP's logit scale of at least `threshold`, whose cosine is at
/// least the floor, best first (ties by list order), one entry for each
/// label, at most `max`.
pub fn matches(
    v: &[f32],
    vocab: &[Vec<f32>],
    labels: &[&str],
    scoring: &Scoring,
) -> Vec<KeywordScore> {
    let n = vocab.len().min(labels.len());
    if n == 0 {
        return Vec::new();
    }
    let sims: Vec<f32> = vocab[..n].iter().map(|w| dot(v, w)).collect();
    let top = sims.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f64> = sims
        .iter()
        .map(|s| f64::from(LOGIT_SCALE * (s - top)).exp())
        .collect();
    let sum: f64 = exps.iter().sum::<f64>().max(f64::MIN_POSITIVE);
    let mut order: Vec<(usize, f32)> = exps
        .iter()
        .enumerate()
        .map(|(i, e)| (i, (e / sum) as f32))
        .filter(|&(i, p)| {
            p.is_finite() && p >= scoring.threshold && scoring.floor.is_none_or(|f| sims[i] >= f)
        })
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut out: Vec<KeywordScore> = Vec::new();
    for (i, score) in order {
        if out.len() >= scoring.max {
            break;
        }
        if labels[i].is_empty() || out.iter().any(|k| k.label == labels[i]) {
            continue;
        }
        out.push(KeywordScore {
            label: labels[i].to_owned(),
            score,
        });
    }
    out
}

/// True when a vector may be stored for a model of `dim`: the right length,
/// every number finite, and not of zero length.
pub fn usable_vector(v: &[f32], dim: u32) -> bool {
    v.len() == dim as usize && v.iter().all(|x| x.is_finite()) && v.iter().any(|x| *x != 0.0)
}

/// A vector as stored: little-endian float32.
pub fn vector_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// A stored vector read back; None when its length is not `dim × 4`.
pub fn vector_from_bytes(bytes: &[u8], dim: usize) -> Option<Vec<f32>> {
    (bytes.len() == dim * 4).then(|| {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_lose_every_tag() {
        assert_eq!(
            clean_caption("</s><s>A dog <pad> on a <loc_12>beach. </s>").as_deref(),
            Some("A dog on a beach.")
        );
        assert_eq!(clean_caption("<s></s>  "), None);
        assert_eq!(clean_caption("a < b").as_deref(), Some("a < b"));
    }

    #[test]
    fn objects_are_counted_and_ordered() {
        let raw = "</s><s>dog<loc_1><loc_2><loc_3><loc_4>Person<loc_5><loc_6><loc_7><loc_8>\
                   <loc_9><loc_10><loc_11><loc_12>car<loc_1><loc_2><loc_3><loc_4></s>";
        assert_eq!(
            count_objects(raw),
            vec![
                ObjectCount {
                    label: "person".into(),
                    count: 2
                },
                ObjectCount {
                    label: "car".into(),
                    count: 1
                },
                ObjectCount {
                    label: "dog".into(),
                    count: 1
                },
            ]
        );
        assert!(count_objects("<s>nothing here</s>").is_empty());
        assert!(count_objects("cat<loc_1><loc_2>").is_empty());
    }

    #[test]
    fn objects_keep_their_places() {
        let found = found_objects(
            "</s><s>Dog<loc_0><loc_250><loc_499><loc_999><loc_9><loc_9><loc_9><loc_9>\
             car<loc_600><loc_100><loc_700><loc_200></s>",
        );
        let labels: Vec<&str> = found.iter().map(|f| f.label.as_str()).collect();
        assert_eq!(labels, ["dog", "car"], "the second dog has no size");
        let r = found[0].at;
        for (got, want) in [(r.x, 0.0005), (r.y, 0.2505), (r.w, 0.499), (r.h, 0.749)] {
            assert!((got - want).abs() < 1e-9, "{got} {want}");
        }
        assert_eq!(found[0].score, None);
    }

    #[test]
    fn keywords_follow_the_softmax_threshold_order_and_cap() {
        let words: Vec<String> = (0..20).map(|i| format!("w{i}")).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        // Twenty prompts the picture matches equally well, so each has 1/20.
        let vocab: Vec<Vec<f32>> = (0..20).map(|_| vec![1.0, 0.0]).collect();
        let v = [1.0, 0.0];
        let k = keywords(&v, &vocab, &words, 0.04);
        assert_eq!(k.len(), MAX_KEYWORDS);
        assert_eq!(k[0].label, "w0");
        assert_eq!(k[11].label, "w11");
        assert!((k[0].score - 0.05).abs() < 1e-6);
        // Above the threshold nothing passes.
        assert!(keywords(&v, &vocab, &words, 0.06).is_empty());
        // One clear winner takes nearly all of the softmax.
        let vocab = vec![vec![1.0, 0.0], vec![0.0, 1.0], vec![0.6, 0.8]];
        let k = keywords(&v, &vocab, &words[..3], 0.05);
        assert_eq!(k.len(), 1);
        assert_eq!(k[0].label, "w0");
        assert!(k[0].score > 0.99);
    }

    #[test]
    fn vectors_are_checked_and_round_trip() {
        assert!(usable_vector(&[0.6, 0.8], 2));
        assert!(!usable_vector(&[0.6, 0.8], 3));
        assert!(!usable_vector(&[0.0, 0.0], 2));
        assert!(!usable_vector(&[f32::NAN, 1.0], 2));
        let v = unit(vec![3.0, 4.0]);
        assert_eq!(v, vec![0.6, 0.8]);
        assert_eq!(vector_from_bytes(&vector_bytes(&v), 2), Some(v));
        assert_eq!(vector_from_bytes(&[0; 7], 2), None);
        assert_eq!(unit(vec![0.0, 0.0]), vec![0.0, 0.0]);
    }
}
