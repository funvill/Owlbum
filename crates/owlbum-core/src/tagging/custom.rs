//! The custom models the user added (docs/07-tagging.md, "Custom
//! models"): kept in `<app data>/models/custom.json` with their pins, and
//! turned into catalogue entries of the `species` part.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::catalogue::{Family, Licence, Method, ModelChoice, ModelFile, Size};
use super::hf::{self, Entry, Kind};

/// The file, inside `<app data>/models`.
pub const FILE: &str = "custom.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    models: Vec<Entry>,
}

fn path(models: &Path) -> PathBuf {
    models.join(FILE)
}

fn hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn safe_path(p: &str) -> bool {
    !p.is_empty()
        && !p.contains("..")
        && !p.contains('\\')
        && !p.contains(':')
        && !p.starts_with('/')
        && p.len() <= 200
}

/// True when a stored entry is one Add could have made: anything else in
/// the file is ignored, so a hand-edited file cannot name other hosts,
/// paths outside the model's folder, or unpinned files.
pub fn sound(e: &Entry) -> bool {
    hf::valid_repo(&e.repo)
        && hf::valid_revision(&e.revision)
        && e.id == hf::model_id(&e.repo, &e.revision)
        && !e.licence.is_empty()
        && e.licence.len() <= 64
        && e.threshold > 0.0
        && e.threshold < 1.0
        && e.files.iter().any(|f| f.path == e.onnx)
        && match e.kind {
            Kind::Classifier => e.files.iter().any(|f| f.path == hf::CONFIG),
            Kind::Clip => {
                e.text_onnx
                    .as_ref()
                    .is_some_and(|t| t != &e.onnx && e.files.iter().any(|f| &f.path == t))
                    && e.files.iter().any(|f| f.path == hf::TOKENIZER)
                    && e.min_cosine.is_some_and(|c| c > -1.0 && c < 1.0)
            }
        }
        && e.files.iter().map(|f| f.bytes).sum::<u64>() <= hf::MAX_BYTES
        && e.files
            .iter()
            .all(|f| safe_path(&f.path) && f.bytes > 0 && hex64(&f.sha256))
}

/// The added models; none when the file is missing or unreadable.
pub fn load(models: &Path) -> Vec<Entry> {
    let Ok(bytes) = std::fs::read(path(models)) else {
        return Vec::new();
    };
    let stored: Stored = serde_json::from_slice(&bytes).unwrap_or_default();
    let mut out: Vec<Entry> = Vec::new();
    for e in stored.models {
        if sound(&e) && !out.iter().any(|o| o.id == e.id) {
            out.push(e);
        } else {
            tracing::warn!(target: "tagging", "custom.json: ignored an entry for {}", e.repo);
        }
    }
    out
}

/// Writes the list, through a temporary file and a rename.
pub fn save(models: &Path, entries: &[Entry]) -> std::io::Result<()> {
    std::fs::create_dir_all(models)?;
    let stored = Stored {
        models: entries.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
    let tmp = models.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path(models))
}

fn leak(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

/// A catalogue entry for an added model. Its strings live as long as the
/// program; this runs once for each model when it is added or read at
/// start. `family` is [`Family::Classifier`] (a CLIP entry becomes
/// [`Family::ClipSpecies`]), or the fake in tests. A CLIP entry's files are
/// kept in Add's order: tokenizer, image encoder, text encoder.
pub fn choice(e: &Entry, family: Family) -> ModelChoice {
    let family = match (family, e.kind) {
        (Family::Classifier, Kind::Clip) => Family::ClipSpecies,
        (f, _) => f,
    };
    let mut ordered: Vec<&hf::EntryFile> = e.files.iter().collect();
    // The ONNX files in the order the runner reads them: the image
    // encoder (or the classifier) first.
    ordered.sort_by_key(|f| {
        (
            f.path.ends_with(".onnx"),
            Some(&f.path) == e.text_onnx.as_ref(),
        )
    });
    let files: Vec<ModelFile> = ordered
        .into_iter()
        .map(|f| ModelFile {
            path: leak(&f.path),
            bytes: f.bytes,
            sha256: leak(&f.sha256),
        })
        .collect();
    let repo = leak(&e.repo);
    ModelChoice {
        id: leak(&e.id),
        // A classifier, or a CLIP model run against the species list.
        method: if family == Family::ClipSpecies || (family == Family::Fake && e.kind == Kind::Clip)
        {
            Method::MatchWords
        } else {
            Method::Classify
        },
        family,
        size: Size::Smaller,
        label: repo,
        repo,
        revision: leak(&e.revision),
        files: Box::leak(files.into_boxed_slice()),
        licence: Licence::Other(leak(&e.licence)),
        seconds_per_photo: 0.1,
        dim: None,
        keyword_threshold: Some(e.threshold),
        meaning_threshold: e.min_cosine,
    }
}

/// The ONNX file of a custom model's files: the first that ends in
/// `.onnx` (a CLIP model's image encoder).
pub fn onnx_file(m: &ModelChoice) -> Option<&'static str> {
    onnx_files(m).next()
}

/// A CLIP model's text encoder: its second ONNX file.
pub fn text_onnx_file(m: &ModelChoice) -> Option<&'static str> {
    onnx_files(m).nth(1)
}

fn onnx_files(m: &ModelChoice) -> impl Iterator<Item = &'static str> {
    m.files
        .iter()
        .map(|f| f.path)
        .filter(|p| p.ends_with(".onnx"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tagging::hf::tests::{ApiFetch, BIRD, BIRD_REV};

    fn bird() -> Entry {
        hf::pin(&ApiFetch::bird(), BIRD, BIRD_REV).unwrap()
    }

    #[test]
    fn entries_are_saved_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).is_empty());
        let e = bird();
        save(dir.path(), std::slice::from_ref(&e)).unwrap();
        assert_eq!(load(dir.path()), std::slice::from_ref(&e));
        let m = choice(&e, Family::Classifier);
        assert_eq!(m.method, Method::Classify);
        assert_eq!(m.label, BIRD);
        assert_eq!(m.licence.as_str(), "mit");
        assert_eq!(m.bytes(), 33_774_613);
        assert_eq!(onnx_file(&m), Some("onnx/model.onnx"));
        assert_eq!(m.keyword_threshold, Some(0.25));
    }

    #[test]
    fn a_clip_entry_is_kept_with_its_two_encoders() {
        use crate::tagging::hf::tests::{BIOCLIP, BIOCLIP_REV};
        let dir = tempfile::tempdir().unwrap();
        let e = hf::pin(&ApiFetch::bioclip(), BIOCLIP, BIOCLIP_REV).unwrap();
        save(dir.path(), std::slice::from_ref(&e)).unwrap();
        assert_eq!(load(dir.path()), std::slice::from_ref(&e));
        let m = choice(&e, Family::Classifier);
        assert_eq!(m.family, Family::ClipSpecies);
        assert_eq!(onnx_file(&m), Some("image_encoder_fp16.onnx"));
        assert_eq!(text_onnx_file(&m), Some("text_encoder_fp16.onnx"));
        assert_eq!(m.keyword_threshold, Some(0.25));
        assert_eq!(m.meaning_threshold, Some(0.30));
        assert_eq!(choice(&e, Family::Fake).family, Family::Fake);
        // Its pins must name both encoders and the tokenizer.
        let bad = |f: &dyn Fn(&mut Entry)| {
            let mut b = e.clone();
            f(&mut b);
            sound(&b)
        };
        assert!(sound(&e));
        assert!(!bad(&|b| b.text_onnx = None));
        assert!(!bad(&|b| b.text_onnx = Some(b.onnx.clone())));
        assert!(!bad(&|b| b.files.retain(|f| f.path != hf::TOKENIZER)));
        assert!(!bad(&|b| b.min_cosine = None));
        // An entry saved before CLIP models reads as a classifier.
        let old = serde_json::to_value(bird()).unwrap();
        let mut old = old.as_object().unwrap().clone();
        old.remove("kind");
        let back: Entry = serde_json::from_value(serde_json::Value::Object(old)).unwrap();
        assert_eq!(back.kind, Kind::Classifier);
    }

    #[test]
    fn an_entry_add_could_not_have_made_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let good = bird();
        let bad = |f: &dyn Fn(&mut Entry)| {
            let mut e = good.clone();
            f(&mut e);
            e
        };
        let entries = [
            bad(&|e| e.files[2].path = "../../evil.onnx".into()),
            bad(&|e| e.onnx = "other.onnx".into()),
            bad(&|e| e.files[0].sha256 = "x".into()),
            bad(&|e| e.repo = "https://evil.example.com/x".into()),
            bad(&|e| e.id = "clip-base-q8".into()),
            bad(&|e| e.threshold = 0.0),
            good.clone(),
            good.clone(),
        ];
        save(dir.path(), &entries).unwrap();
        assert_eq!(load(dir.path()), [good]);
        std::fs::write(dir.path().join(FILE), b"not json").unwrap();
        assert!(load(dir.path()).is_empty());
    }
}
