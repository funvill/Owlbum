//! The custom models the user added (docs/07-tagging.md, "Custom
//! models"): kept in `<app data>/models/custom.json` with their pins, and
//! turned into catalogue entries of the `species` part.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::catalogue::{Family, Licence, Method, ModelChoice, ModelFile, Size};
use super::hf::{self, Entry, Kind, Source};

/// The file, inside `<app data>/models`.
pub const FILE: &str = "custom.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    models: Vec<Entry>,
}

/// The most a model added from this computer may hold, all files
/// together (issue 310).
pub const MAX_LOCAL_BYTES: u64 = 4_000_000_000;

/// A model added from this computer is named after its folder: 1 to 100
/// characters, no control characters.
pub fn local_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=100).contains(&n) && !name.chars().any(char::is_control) && name.trim() == name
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
    let (named, limit) = match e.source {
        Source::Hub => (
            hf::valid_repo(&e.repo)
                && hf::valid_revision(&e.revision)
                && e.id == hf::model_id(&e.repo, &e.revision),
            hf::MAX_BYTES,
        ),
        Source::Local => (
            local_name(&e.repo)
                && hf::valid_revision(&e.revision)
                && e.id == hf::local_id(&e.repo, &e.revision)
                && matches!(e.kind, Kind::Classifier | Kind::Detector),
            MAX_LOCAL_BYTES,
        ),
    };
    named
        && !e.licence.is_empty()
        && e.licence.len() <= 64
        && e.threshold > 0.0
        && e.threshold < 1.0
        && e.files.iter().any(|f| f.path == e.onnx)
        && match e.kind {
            Kind::Classifier | Kind::Detector => {
                e.files.iter().any(|f| f.path == hf::CONFIG)
                    && (e.kind != Kind::Detector
                        || e.files.iter().any(|f| f.path == hf::PREPROCESSOR))
            }
            Kind::Clip => {
                e.text_onnx
                    .as_ref()
                    .is_some_and(|t| t != &e.onnx && e.files.iter().any(|f| &f.path == t))
                    && e.files.iter().any(|f| f.path == hf::TOKENIZER)
                    && e.min_cosine.is_some_and(|c| c > -1.0 && c < 1.0)
            }
        }
        && e.files.iter().map(|f| f.bytes).sum::<u64>() <= limit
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

/// The README's `license:` line, in the front matter between its first
/// two `---` lines, as Hugging Face model cards give it.
fn readme_licence(text: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    for line in lines {
        let line = line.trim();
        if line == "---" {
            break;
        }
        if let Some(v) = line.strip_prefix("license:") {
            let v = v.trim().trim_matches(['"', '\'']).trim();
            if !v.is_empty() && v.len() <= 64 && !v.chars().any(char::is_control) {
                return Some(v.to_owned());
            }
        }
    }
    None
}

/// Copies `from` to `to`, answering its SHA-256.
fn copy_hashed(from: &Path, to: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    let mut input = std::fs::File::open(from)?;
    let mut output = std::io::BufWriter::new(std::fs::File::create(to)?);
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        output.write_all(&buf[..n])?;
    }
    output.flush()?;
    output
        .into_inner()
        .map_err(|e| e.into_error())?
        .sync_all()?;
    Ok(super::install::hex(&hash.finalize()))
}

/// A model folder on this computer (issue 310), checked as Add checks a
/// Hugging Face classifier and copied into `<models>/<id>/`, so the folder
/// can go afterwards. It holds one ONNX file (and its external data file,
/// if any), `config.json`, and optionally `preprocessor_config.json` and
/// a `README.md` whose `license:` line names the licence. A model already
/// copied is not copied again. The error is the sentence to show.
pub fn from_folder(folder: &Path, models: &Path) -> Result<Entry, String> {
    folder_entry(folder, Some(models))
}

/// Validate and hash a local model without making a copy or registering it.
pub fn inspect_folder(folder: &Path) -> Result<Entry, String> {
    folder_entry(folder, None)
}

fn folder_entry(folder: &Path, models: Option<&Path>) -> Result<Entry, String> {
    use crate::text::tagging as words;
    let raw_name = folder
        .file_name()
        .map(|n| n.to_string_lossy().trim().to_owned())
        .unwrap_or_default();
    let name: String = if raw_name.is_empty() {
        "model".to_owned()
    } else {
        raw_name
            .chars()
            .filter(|c| !c.is_control())
            .take(100)
            .collect::<String>()
            .trim()
            .to_owned()
    };
    let mut names: Vec<(String, u64)> = Vec::new();
    for item in std::fs::read_dir(folder).map_err(|e| words::local_copy_failed(&e.to_string()))? {
        let item = item.map_err(|e| words::local_copy_failed(&e.to_string()))?;
        let meta = item
            .metadata()
            .map_err(|e| words::local_copy_failed(&e.to_string()))?;
        if meta.is_file()
            && let Some(n) = item.file_name().to_str()
        {
            names.push((n.to_owned(), meta.len()));
        }
    }
    names.sort();
    let onnx: Vec<&(String, u64)> = names
        .iter()
        .filter(|(n, _)| n.to_ascii_lowercase().ends_with(".onnx"))
        .collect();
    let onnx = match onnx.as_slice() {
        [] => return Err(words::LOCAL_NO_ONNX.to_owned()),
        [one] => one.0.clone(),
        _ => return Err(words::LOCAL_MANY_ONNX.to_owned()),
    };
    // The ONNX file's external data file, if it has one.
    let data: Vec<String> = names
        .iter()
        .map(|(n, _)| n.clone())
        .filter(|n| hf::external_data(&onnx, n))
        .collect();
    if !names.iter().any(|(n, _)| n == hf::CONFIG) {
        return Err(words::LOCAL_NO_CONFIG.to_owned());
    }
    let read_json = |file: &str| -> Result<serde_json::Value, String> {
        let path = folder.join(file);
        let size = std::fs::metadata(&path)
            .map(|m| m.len())
            .unwrap_or(u64::MAX);
        if size > hf::MAX_JSON {
            return Err(words::not_usable(&name, words::WHY_NO_CONFIG));
        }
        let bytes = std::fs::read(&path).map_err(|e| words::local_copy_failed(&e.to_string()))?;
        hf::json(&bytes).map_err(|_| words::not_usable(&name, words::WHY_NO_CONFIG))
    };
    let config = read_json(hf::CONFIG)?;
    let has_pre = names.iter().any(|(n, _)| n == hf::PREPROCESSOR);
    let pre = if has_pre {
        Some(read_json(hf::PREPROCESSOR)?)
    } else {
        None
    };
    let detector = config["model_type"].as_str() == Some("d_fine");
    let labels = if detector {
        let pre = pre
            .as_ref()
            .ok_or_else(|| words::not_usable(&name, "the detector has no picture settings"))?;
        super::detect::parse(&config, pre).map(|s| s.labels.len())
    } else {
        super::classify::parse(&config, pre.as_ref()).map(|s| s.labels.len())
    }
    .map_err(|r| words::not_usable(&name, &r))?;
    let mut keep: Vec<String> = vec![hf::CONFIG.to_owned()];
    if has_pre {
        keep.push(hf::PREPROCESSOR.to_owned());
    }
    keep.extend(data);
    keep.push(onnx.clone());
    let size = |n: &str| names.iter().find(|(m, _)| m == n).map_or(0, |(_, b)| *b);
    let total: u64 = keep.iter().map(|n| size(n)).sum();
    if total > MAX_LOCAL_BYTES {
        return Err(words::local_too_large(
            &hf::size_text(total),
            &hf::size_text(MAX_LOCAL_BYTES),
        ));
    }
    let licence = std::fs::read_to_string(folder.join("README.md"))
        .ok()
        .and_then(|t| readme_licence(&t))
        .unwrap_or_else(|| words::LICENCE_NOT_STATED.to_owned());

    // Copied into a folder of its own first: the id needs the ONNX
    // file's hash.
    let failed = |e: std::io::Error| words::local_copy_failed(&e.to_string());
    let incoming =
        models.map(|m| m.join(format!("local-incoming-{}", uuid::Uuid::new_v4().simple())));
    if let Some(dir) = &incoming {
        std::fs::create_dir_all(dir).map_err(failed)?;
    }
    let copied = (|| -> std::io::Result<Vec<hf::EntryFile>> {
        let mut files = Vec::new();
        for n in &keep {
            let sha256 = match &incoming {
                Some(dir) => copy_hashed(&folder.join(n), &dir.join(n))?,
                None => {
                    use sha2::{Digest, Sha256};
                    use std::io::Read;
                    let mut file = std::fs::File::open(folder.join(n))?;
                    let mut hash = Sha256::new();
                    let mut buf = vec![0u8; 1 << 20];
                    loop {
                        let count = file.read(&mut buf)?;
                        if count == 0 {
                            break;
                        }
                        hash.update(&buf[..count]);
                    }
                    super::install::hex(&hash.finalize())
                }
            };
            files.push(hf::EntryFile {
                path: n.clone(),
                bytes: std::fs::metadata(folder.join(n))?.len(),
                sha256,
            });
        }
        Ok(files)
    })();
    let files = match copied {
        Ok(f) => f,
        Err(e) => {
            if let Some(dir) = &incoming {
                let _ = std::fs::remove_dir_all(dir);
            }
            return Err(failed(e));
        }
    };
    let onnx_sha = files
        .iter()
        .find(|f| f.path == onnx)
        .map(|f| f.sha256.clone())
        .unwrap_or_default();
    let revision = onnx_sha[..40.min(onnx_sha.len())].to_owned();
    let entry = Entry {
        id: hf::local_id(&name, &revision),
        repo: name,
        revision,
        licence,
        onnx,
        files,
        labels: labels as u32,
        threshold: if detector {
            super::detect::THRESHOLD
        } else {
            super::classify::SPECIES_THRESHOLD
        },
        kind: if detector {
            Kind::Detector
        } else {
            Kind::Classifier
        },
        text_onnx: None,
        min_cosine: None,
        source: Source::Local,
    };
    let (Some(models), Some(incoming)) = (models, incoming) else {
        return Ok(entry);
    };
    let dir = models.join(&entry.id);
    if dir.exists() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    if let Err(e) = std::fs::rename(&incoming, &dir) {
        let _ = std::fs::remove_dir_all(&incoming);
        return Err(failed(e));
    }
    Ok(entry)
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
        (Family::Classifier, Kind::Detector) => Family::Detector,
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
        method: if e.kind == Kind::Detector {
            Method::Detect
        } else if family == Family::ClipSpecies || (family == Family::Fake && e.kind == Kind::Clip)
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
    fn a_local_dfine_folder_is_inferred_and_copied_as_a_detector() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("my-objects");
        let models = temp.path().join("models");
        std::fs::create_dir(&source).unwrap();
        std::fs::write(
            source.join(hf::CONFIG),
            include_bytes!("hf_fixtures/dfine_config.json"),
        )
        .unwrap();
        std::fs::write(
            source.join(hf::PREPROCESSOR),
            include_bytes!("hf_fixtures/dfine_preprocessor.json"),
        )
        .unwrap();
        std::fs::write(source.join("model.onnx"), b"fixture weights, not executed").unwrap();
        std::fs::write(source.join("README.md"), "---\nlicense: apache-2.0\n---\n").unwrap();
        let preview = inspect_folder(&source).unwrap();
        assert_eq!(preview.kind, Kind::Detector);
        assert!(sound(&preview));
        assert!(!models.exists());
        let copied = from_folder(&source, &models).unwrap();
        assert_eq!(preview, copied);
        let model = choice(&copied, Family::Classifier);
        assert_eq!(model.method, Method::Detect);
        assert_eq!(model.family, Family::Detector);
        assert_eq!(model.keyword_threshold, Some(0.5));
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

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/tagging/hf_fixtures")
                .join(name),
        )
        .unwrap()
    }

    /// A model folder as the conversion script writes it.
    fn folder(root: &Path) -> PathBuf {
        let f = root.join("Owlbum birds");
        std::fs::create_dir_all(&f).unwrap();
        std::fs::write(f.join("config.json"), fixture("bird_config.json")).unwrap();
        std::fs::write(
            f.join("preprocessor_config.json"),
            fixture("bird_preprocessor_config.json"),
        )
        .unwrap();
        std::fs::write(f.join("model.onnx"), b"not really a model").unwrap();
        std::fs::write(f.join("model.onnx.data"), b"weights").unwrap();
        std::fs::write(
            f.join("README.md"),
            "---
license: cc-by-nc-4.0
base_model: x
---
# Birds
",
        )
        .unwrap();
        std::fs::write(f.join("notes.txt"), b"left behind").unwrap();
        f
    }

    #[test]
    fn a_model_folder_is_checked_copied_and_kept() {
        let src = tempfile::tempdir().unwrap();
        let models = tempfile::tempdir().unwrap();
        let f = folder(src.path());
        let e = from_folder(&f, models.path()).unwrap();
        assert_eq!(e.source, Source::Local);
        assert_eq!(e.repo, "Owlbum birds");
        assert!(e.id.starts_with("local-owlbum-birds-"), "{}", e.id);
        assert_eq!(e.licence, "cc-by-nc-4.0");
        assert_eq!(e.onnx, "model.onnx");
        let paths: Vec<&str> = e.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                hf::CONFIG,
                hf::PREPROCESSOR,
                "model.onnx.data",
                "model.onnx"
            ]
        );
        assert!(sound(&e));
        // The files were copied: the folder can go.
        std::fs::remove_dir_all(&f).unwrap();
        let dir = models.path().join(&e.id);
        assert_eq!(
            std::fs::read(dir.join("model.onnx.data")).unwrap(),
            b"weights"
        );
        assert!(!dir.join("notes.txt").exists());
        assert_eq!(
            std::fs::read_dir(models.path()).unwrap().count(),
            1,
            "no incoming folder is left"
        );
        // It is kept in custom.json like any added model.
        save(models.path(), std::slice::from_ref(&e)).unwrap();
        assert_eq!(load(models.path()), std::slice::from_ref(&e));
        let m = choice(&e, Family::Classifier);
        assert_eq!(m.method, Method::Classify);
        assert_eq!(onnx_file(&m), Some("model.onnx"));
        // A local entry cannot claim a Hugging Face id, or be a CLIP model.
        let mut bad = e.clone();
        bad.id = hf::model_id(&e.repo, &e.revision);
        assert!(!sound(&bad));
        let mut clip = e.clone();
        clip.kind = Kind::Clip;
        assert!(!sound(&clip));
    }

    #[test]
    fn a_folder_that_is_not_a_model_says_why() {
        use crate::text::tagging as words;
        let src = tempfile::tempdir().unwrap();
        let models = tempfile::tempdir().unwrap();
        let f = folder(src.path());
        std::fs::write(f.join("README.md"), "no front matter").unwrap();
        assert_eq!(
            from_folder(&f, models.path()).unwrap().licence,
            words::LICENCE_NOT_STATED
        );
        std::fs::write(f.join("other.onnx"), b"x").unwrap();
        assert_eq!(
            from_folder(&f, models.path()).unwrap_err(),
            words::LOCAL_MANY_ONNX
        );
        std::fs::remove_file(f.join("other.onnx")).unwrap();
        std::fs::remove_file(f.join("model.onnx")).unwrap();
        assert_eq!(
            from_folder(&f, models.path()).unwrap_err(),
            words::LOCAL_NO_ONNX
        );
        std::fs::write(f.join("model.onnx"), b"x").unwrap();
        std::fs::remove_file(f.join("config.json")).unwrap();
        assert_eq!(
            from_folder(&f, models.path()).unwrap_err(),
            words::LOCAL_NO_CONFIG
        );
        std::fs::write(f.join("config.json"), b"{}").unwrap();
        assert!(
            from_folder(&f, models.path())
                .unwrap_err()
                .starts_with("Owlbum birds can't be used:")
        );
    }
}
