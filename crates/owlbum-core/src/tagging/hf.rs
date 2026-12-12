//! Finding and adding custom models on Hugging Face (docs/07-tagging.md,
//! "Custom models"): the search, the "works with Owlbum" filter, and the
//! pinned entry Add makes. Requests go through the download module's
//! checked client: HTTPS, Hugging Face hosts only on every hop, no account.
//! Only JSON is read here; nothing from a repository is ever run.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use ts_rs::TS;

use super::classify;
use super::download::{Fetch, SmallError, fetch_small};
use super::zeroshot;
use crate::text::tagging as words;

/// The Hugging Face API.
pub const API: &str = "https://huggingface.co/api/models";
/// The most a custom model may download, all files together (600 MB
/// until issue 310).
pub const MAX_BYTES: u64 = 2_000_000_000;
/// Results asked for in one search.
pub const SEARCH_LIMIT: usize = 30;
/// Usable results whose sizes are looked up after a search.
pub const DETAILS: usize = 8;
/// The largest API answer or JSON file read.
pub const MAX_JSON: u64 = 16_000_000;
/// The ONNX files Owlbum runs, in order of preference.
pub const ONNX_CHOICES: [&str; 5] = [
    "onnx/model.onnx",
    "model.onnx",
    "onnx/model_quantized.onnx",
    "onnx/model_int8.onnx",
    "model_quantized.onnx",
];
/// The labels and settings files.
pub const CONFIG: &str = "config.json";
pub const PREPROCESSOR: &str = "preprocessor_config.json";
/// A CLIP-family model's tokenizer.
pub const TOKENIZER: &str = "tokenizer.json";
/// The pipeline tag of CLIP-family models.
pub const ZERO_SHOT: &str = "zero-shot-image-classification";

/// How a custom model is laid out, and so how it is run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// (a) An ONNX image classifier: one picture in, a score per label out.
    #[default]
    Classifier,
    /// A supported D-FINE object detector.
    Detector,
    /// (b) A CLIP-family model such as BioCLIP: an image encoder and a text
    /// encoder, run against the species list compiled into Owlbum.
    Clip,
}

/// One search result as Settings shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct HfModel {
    /// `owner/name`.
    pub repo: String,
    /// The commit the search saw: 40 hex characters.
    pub revision: String,
    pub downloads: u64,
    pub likes: u64,
    /// As the repository states it, such as `mit`; null when not stated.
    pub licence: Option<String>,
    /// The files Owlbum would download, when looked up.
    pub bytes: Option<u64>,
    /// Why Owlbum can't run it; null when it can (as far as the search
    /// can tell: Add checks the labels too).
    pub why_not: Option<String>,
    /// Already among the added models.
    pub added: bool,
}

/// `tagging_hf_search`'s reply: usable models first, then the rest, each
/// group by downloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct HfSearch {
    pub models: Vec<HfModel>,
}

/// A file of a repository as the API lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sibling {
    pub name: String,
    pub size: Option<u64>,
    /// The SHA-256 of a file kept in LFS.
    pub sha256: Option<String>,
}

/// One repository as the API describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub repo: String,
    pub revision: String,
    pub gated: bool,
    pub private: bool,
    pub pipeline: Option<String>,
    pub licence: Option<String>,
    pub downloads: u64,
    pub likes: u64,
    pub files: Vec<Sibling>,
}

/// True for `owner/name` with Hugging Face's characters.
pub fn valid_repo(repo: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && p.len() <= 96
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            && !p.starts_with(['.', '-'])
            && !p.contains("..")
    };
    matches!(repo.split_once('/'), Some((a, b)) if part(a) && part(b))
}

/// A model link accepted by Add Model. The reference is resolved to a
/// commit before any files are pinned. Other hosts and Hub product types
/// are rejected locally; they are never fetched.
pub fn model_link(source: &str) -> Result<(String, String), String> {
    let source = source.trim();
    let path = if let Some(rest) = source.strip_prefix("https://") {
        rest.strip_prefix("huggingface.co/")
            .or_else(|| rest.strip_prefix("hf.co/"))
            .ok_or_else(|| words::BAD_REPO.to_owned())?
    } else if let Some(rest) = source.strip_prefix("huggingface.co/") {
        rest
    } else if let Some(rest) = source.strip_prefix("hf.co/") {
        rest
    } else {
        source
    };
    let path = path
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/');
    let parts: Vec<_> = path.split('/').collect();
    if parts.len() < 2 || matches!(parts[0], "datasets" | "spaces") {
        return Err(words::BAD_REPO.to_owned());
    }
    let repo = format!("{}/{}", parts[0], parts[1]);
    if !valid_repo(&repo) {
        return Err(words::BAD_REPO.to_owned());
    }
    let reference = match parts.as_slice() {
        [_, _] => "main",
        [_, _, "tree" | "blob" | "resolve", revision, ..]
            if !revision.is_empty()
                && !revision.contains("..")
                && revision
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.')) =>
        {
            revision
        }
        _ => return Err(words::BAD_REPO.to_owned()),
    };
    Ok((repo, reference.to_owned()))
}

/// Read only the model's metadata and small settings, without registering
/// it or downloading its model files.
pub fn inspect(fetch: &dyn Fetch, source: &str) -> Result<Entry, String> {
    let (repo, reference) = model_link(source)?;
    let bytes = fetch_small(fetch, &info_url(&repo, &reference), MAX_JSON)
        .map_err(|e| failed(e, Some(&repo)))?;
    let listed = listing(&json(&bytes)?)
        .filter(|l| l.repo == repo && valid_revision(&l.revision))
        .ok_or_else(|| words::HF_BAD_ANSWER.to_owned())?;
    pin(fetch, &repo, &listed.revision)
}

/// True for 40 lower-case hex characters.
pub fn valid_revision(rev: &str) -> bool {
    rev.len() == 40
        && rev
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Percent-encodes everything but the unreserved characters.
fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The search text, trimmed; None when it is shorter than 2 characters.
pub fn search_text(query: &str) -> Option<String> {
    let q: String = query.trim().chars().take(100).collect();
    (q.chars().count() >= 2).then_some(q)
}

/// The search: ONNX image classifiers matching the text, most downloaded
/// first, with their file lists.
pub fn search_url(query: &str) -> String {
    search_url_for(query, "image-classification")
}

/// The second search: ONNX CLIP-family (zero-shot) models.
pub fn zero_shot_url(query: &str) -> String {
    search_url_for(query, ZERO_SHOT)
}

fn search_url_for(query: &str, pipeline: &str) -> String {
    format!(
        "{API}?search={}&pipeline_tag={pipeline}&filter=onnx&sort=downloads&direction=-1&limit={SEARCH_LIMIT}&full=true",
        encode(query)
    )
}

/// One repository at one commit, with file sizes and LFS hashes.
pub fn info_url(repo: &str, revision: &str) -> String {
    format!("{API}/{repo}/revision/{revision}?blobs=true")
}

/// A file of a repository at one commit.
pub fn file_url(repo: &str, revision: &str, path: &str) -> String {
    format!("https://huggingface.co/{repo}/resolve/{revision}/{path}")
}

/// Reads one model object of the API.
pub fn listing(v: &Value) -> Option<Listing> {
    let repo = v["id"]
        .as_str()
        .or_else(|| v["modelId"].as_str())?
        .to_owned();
    let revision = v["sha"].as_str()?.to_owned();
    if !valid_repo(&repo) || !valid_revision(&revision) {
        return None;
    }
    let licence = v["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .find_map(|t| t.strip_prefix("license:"))
        .filter(|l| !l.is_empty() && *l != "unknown" && l.len() <= 64)
        .map(str::to_owned)
        .or_else(|| super::detect::original_licence(&repo, &revision).map(str::to_owned));
    let files = v["siblings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some(Sibling {
                name: s["rfilename"].as_str()?.to_owned(),
                size: s["size"].as_u64(),
                sha256: s["lfs"]["sha256"]
                    .as_str()
                    .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                    .map(str::to_ascii_lowercase),
            })
        })
        .collect();
    Some(Listing {
        repo,
        revision,
        // `gated` is false, or "auto" / "manual".
        gated: !matches!(v["gated"], Value::Bool(false) | Value::Null),
        private: v["private"].as_bool().unwrap_or(false),
        pipeline: v["pipeline_tag"].as_str().map(str::to_owned),
        licence,
        downloads: v["downloads"].as_u64().unwrap_or(0),
        likes: v["likes"].as_u64().unwrap_or(0),
        files,
    })
}

/// What the filter makes of a listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judgement {
    pub kind: Kind,
    /// The ONNX file Owlbum would run (a CLIP model's image encoder).
    pub onnx: Option<String>,
    /// A CLIP model's text encoder.
    pub text_onnx: Option<String>,
    /// The files to download, in order: config, preprocessor (when
    /// there is one), the ONNX file's external data (when it has some),
    /// the ONNX file; for a CLIP model the tokenizer, the
    /// image encoder, the text encoder.
    pub files: Vec<String>,
    /// The total, when every file's size is listed.
    pub bytes: Option<u64>,
    /// Why not usable, as the `reason` of "can't be used: {reason}".
    pub why_not: Option<String>,
}

/// The "works with Owlbum" filter (docs/07-tagging.md, "Custom models").
/// Sizes and hashes are checked only when the listing has them (a search
/// result has not; a repository's details have).
pub fn judge(l: &Listing) -> Judgement {
    let detector = l.pipeline.as_deref() == Some("object-detection");
    let has = |name: &str| l.files.iter().find(|f| f.name == name);
    let classifier = ONNX_CHOICES.iter().any(|n| has(n).is_some());
    let clip_pair = || matches!(encoders(l), (Some(_), Some(_)));
    if l.pipeline.as_deref() == Some(ZERO_SHOT)
        || (!classifier && l.pipeline.as_deref() == Some("image-classification") && clip_pair())
    {
        return judge_clip(l);
    }
    let onnx = ONNX_CHOICES
        .iter()
        .find(|n| has(n).is_some())
        .map(|n| (*n).to_owned());
    let mut files = Vec::new();
    if has(CONFIG).is_some() {
        files.push(CONFIG.to_owned());
    }
    if has(PREPROCESSOR).is_some() {
        files.push(PREPROCESSOR.to_owned());
    }
    // The ONNX file's external data (issue 310), downloaded beside it.
    let data: Vec<String> = onnx.as_ref().map_or_else(Vec::new, |o| {
        l.files
            .iter()
            .filter(|f| external_data(o, &f.name))
            .map(|f| f.name.clone())
            .collect()
    });
    files.extend(data.iter().cloned());
    if let Some(o) = &onnx {
        files.push(o.clone());
    }
    let sizes: Option<Vec<u64>> = files.iter().map(|f| has(f).and_then(|s| s.size)).collect();
    let bytes = sizes.map(|s| s.iter().sum());
    // Other files named after the ONNX file are not ones Owlbum knows.
    let external = onnx.as_ref().is_some_and(|o| {
        l.files
            .iter()
            .any(|f| f.name.starts_with(o.as_str()) && f.name != *o && !external_data(o, &f.name))
    });
    let why = if l.gated || l.private {
        Some(words::WHY_GATED.to_owned())
    } else if l.pipeline.as_deref() != Some("image-classification") && !detector {
        Some(words::WHY_NOT_CLASSIFIER.to_owned())
    } else if onnx.is_none() {
        Some(words::WHY_NO_ONNX.to_owned())
    } else if has(CONFIG).is_none() {
        Some(words::WHY_NO_CONFIG.to_owned())
    } else if detector && has(PREPROCESSOR).is_none() {
        Some("the detector has no preprocessor_config.json".to_owned())
    } else if external {
        Some(words::WHY_EXTERNAL_DATA.to_owned())
    } else if l.licence.is_none() {
        Some(words::WHY_NO_LICENCE.to_owned())
    } else if let Some(b) = bytes.filter(|b| *b > MAX_BYTES) {
        Some(words::why_too_large(&size_text(b), &size_text(MAX_BYTES)))
    } else if bytes.is_some()
        && onnx
            .iter()
            .chain(&data)
            .any(|n| has(n).is_some_and(|f| f.sha256.is_none()))
    {
        Some(words::WHY_NO_CHECKSUM.to_owned())
    } else {
        None
    };
    Judgement {
        kind: if detector {
            Kind::Detector
        } else {
            Kind::Classifier
        },
        onnx,
        text_onnx: None,
        files,
        bytes,
        why_not: why,
    }
}

/// True when `name` is the external data file of the ONNX file `onnx`:
/// `model.onnx.data` or `model.onnx_data` (issue 310). It is kept beside
/// the ONNX file, which names it.
pub fn external_data(onnx: &str, name: &str) -> bool {
    name.len() > onnx.len()
        && name.starts_with(onnx)
        && matches!(&name[onnx.len()..], ".data" | "_data")
}

/// A CLIP model's image and text encoders: ONNX files whose names say
/// `image`, `vision` or `visual`, and `text`; the smallest of each when
/// several fit (by name when sizes are not listed).
fn encoders(l: &Listing) -> (Option<String>, Option<String>) {
    let pick = |want: &dyn Fn(&str) -> bool| {
        l.files
            .iter()
            .filter(|f| {
                let n = f.name.to_ascii_lowercase();
                n.ends_with(".onnx") && want(&n)
            })
            .min_by(|a, b| {
                a.size
                    .unwrap_or(u64::MAX)
                    .cmp(&b.size.unwrap_or(u64::MAX))
                    .then(a.name.cmp(&b.name))
            })
            .map(|f| f.name.clone())
    };
    let image = |n: &str| ["image", "vision", "visual"].iter().any(|w| n.contains(w));
    let text = |n: &str| n.contains("text");
    (
        pick(&|n| image(n) && !text(n)),
        pick(&|n| text(n) && !image(n)),
    )
}

/// The filter for layout (b), a CLIP-family model.
fn judge_clip(l: &Listing) -> Judgement {
    let has = |name: &str| l.files.iter().find(|f| f.name == name);
    let (image, text) = encoders(l);
    let mut files = Vec::new();
    if has(TOKENIZER).is_some() {
        files.push(TOKENIZER.to_owned());
    }
    files.extend(image.clone());
    files.extend(text.clone());
    let sizes: Option<Vec<u64>> = files.iter().map(|f| has(f).and_then(|s| s.size)).collect();
    let bytes = sizes.map(|s| s.iter().sum());
    let external = [&image, &text].into_iter().flatten().any(|o| {
        l.files
            .iter()
            .any(|f| f.name.starts_with(o.as_str()) && f.name != *o)
    });
    let why = if l.gated || l.private {
        Some(words::WHY_GATED.to_owned())
    } else if image.is_none() || text.is_none() {
        Some(words::WHY_NO_ENCODERS.to_owned())
    } else if has(TOKENIZER).is_none() {
        Some(words::WHY_NO_TOKENIZER.to_owned())
    } else if external {
        Some(words::WHY_EXTERNAL_DATA.to_owned())
    } else if l.licence.is_none() {
        Some(words::WHY_NO_LICENCE.to_owned())
    } else if let Some(b) = bytes.filter(|b| *b > MAX_BYTES) {
        Some(words::why_too_large(&size_text(b), &size_text(MAX_BYTES)))
    } else if bytes.is_some()
        && [&image, &text]
            .into_iter()
            .flatten()
            .any(|o| has(o).is_some_and(|f| f.sha256.is_none()))
    {
        Some(words::WHY_NO_CHECKSUM.to_owned())
    } else {
        None
    };
    Judgement {
        kind: Kind::Clip,
        onnx: image,
        text_onnx: text,
        files,
        bytes,
        why_not: why,
    }
}

/// "34 MB", "1.3 GB": as Settings writes sizes.
pub fn size_text(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        let mb = bytes as f64 / 1e6;
        if mb >= 10.0 {
            format!("{} MB", mb.round())
        } else {
            format!("{mb:.1} MB")
        }
    }
}

/// The search's results from the API's list answer, judged without sizes.
pub fn results_of(list: &Value) -> Vec<(Listing, Judgement)> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(listing)
        .map(|l| {
            let j = judge(&l);
            (l, j)
        })
        .collect()
}

/// A failure of a request, as the sentence to show.
fn failed(e: SmallError, repo: Option<&str>) -> String {
    match e {
        SmallError::Status(404) if repo.is_some() => words::hf_no_model(repo.unwrap_or_default()),
        SmallError::Status(401 | 403) if repo.is_some() => {
            words::not_usable(repo.unwrap_or_default(), words::WHY_GATED)
        }
        SmallError::Status(s) => words::hf_answered(s),
        SmallError::TooLarge => words::HF_BAD_ANSWER.to_owned(),
        SmallError::Failed(r) => r,
    }
}

pub(super) fn json(bytes: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|_| words::HF_BAD_ANSWER.to_owned())
}

/// Searches Hugging Face. `added` says which repositories are already
/// added. Sizes are looked up for the first [`DETAILS`] usable results.
pub fn search(
    fetch: &dyn Fetch,
    query: &str,
    added: &dyn Fn(&str) -> bool,
) -> Result<HfSearch, String> {
    let q = search_text(query).ok_or_else(|| words::SEARCH_TOO_SHORT.to_owned())?;
    let list = fetch_small(fetch, &search_url(&q), MAX_JSON).map_err(|e| failed(e, None))?;
    let mut found = results_of(&json(&list)?);
    // Other supported pipelines supplement the classifier search; a
    // failed supplementary request does not hide the results we have.
    for url in [zero_shot_url(&q), search_url_for(&q, "object-detection")] {
        if let Some(more) = fetch_small(fetch, &url, MAX_JSON)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        {
            for (l, j) in results_of(&more) {
                if !found.iter().any(|(f, _)| f.repo == l.repo) {
                    found.push((l, j));
                }
            }
        }
    }
    let wanted: Vec<usize> = found
        .iter()
        .enumerate()
        .filter(|(_, (_, j))| j.why_not.is_none())
        .map(|(i, _)| i)
        .take(DETAILS)
        .collect();
    let details: Vec<Option<Listing>> = std::thread::scope(|s| {
        let handles: Vec<_> = wanted
            .iter()
            .map(|&i| {
                let l = &found[i].0;
                s.spawn(move || {
                    fetch_small(fetch, &info_url(&l.repo, &l.revision), MAX_JSON)
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                        .and_then(|v| listing(&v))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().ok().flatten())
            .collect()
    });
    for (i, d) in wanted.into_iter().zip(details) {
        if let Some(d) = d.filter(|d| d.revision == found[i].0.revision) {
            let j = judge(&d);
            found[i] = (d, j);
        }
    }
    let mut models: Vec<HfModel> = found
        .into_iter()
        .map(|(l, j)| HfModel {
            added: added(&l.repo),
            repo: l.repo,
            revision: l.revision,
            downloads: l.downloads,
            likes: l.likes,
            licence: l.licence,
            bytes: j.bytes,
            why_not: j.why_not,
        })
        .collect();
    models.sort_by(|a, b| {
        a.why_not
            .is_some()
            .cmp(&b.why_not.is_some())
            .then(b.downloads.cmp(&a.downloads))
    });
    Ok(HfSearch { models })
}

/// A pinned file of a custom model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryFile {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

/// A custom model as Add pins it and `custom.json` keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub repo: String,
    pub revision: String,
    pub licence: String,
    /// The ONNX file run.
    pub onnx: String,
    pub files: Vec<EntryFile>,
    /// How many labels it has (a CLIP model: names in the species list).
    pub labels: u32,
    /// The smallest score for a species.
    pub threshold: f32,
    /// Classifier or CLIP; entries saved before CLIP models are
    /// classifiers.
    #[serde(default)]
    pub kind: Kind,
    /// A CLIP model's text encoder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_onnx: Option<String>,
    /// A CLIP model: the smallest cosine for a species.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_cosine: Option<f32>,
    /// Where it came from: Hugging Face, or a folder on this computer
    /// (issue 310). Entries saved before are from Hugging Face.
    #[serde(default, skip_serializing_if = "Source::is_hub")]
    pub source: Source,
}

/// Where a custom model came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Added from Hugging Face: `repo` and `revision` pin it, and it is
    /// downloaded.
    #[default]
    Hub,
    /// Added from a folder on this computer (issue 310): `repo` is the
    /// folder's name, `revision` the start of its ONNX file's SHA-256, and
    /// its files were copied in when it was added. It is never downloaded.
    Local,
}

impl Source {
    pub fn is_hub(&self) -> bool {
        *self == Source::Hub
    }
}

/// The id of a model added from a folder: `local-`, the folder's name in
/// lower case with other characters as `-` (at most 40), and the first 8
/// characters of its ONNX file's SHA-256.
pub fn local_id(name: &str, revision: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    format!("local-{name}-{}", &revision[..8.min(revision.len())])
}

/// The id of a custom model: `hf-`, the repository in lower case with
/// other characters as `-`, and the commit's first 8 characters.
pub fn model_id(repo: &str, revision: &str) -> String {
    let name: String = repo
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("hf-{name}-{}", &revision[..8.min(revision.len())])
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Add (docs/07-tagging.md, "Custom models"): reads the repository at the
/// commit the search saw, checks it, reads its labels and picture
/// settings, and pins every file. Downloads only the two small JSON files.
pub fn pin(fetch: &dyn Fetch, repo: &str, revision: &str) -> Result<Entry, String> {
    if !valid_repo(repo) || !valid_revision(revision) {
        return Err(words::BAD_REPO.to_owned());
    }
    let info = fetch_small(fetch, &info_url(repo, revision), MAX_JSON)
        .map_err(|e| failed(e, Some(repo)))?;
    let l = listing(&json(&info)?)
        .filter(|l| l.repo == repo && l.revision == revision)
        .ok_or_else(|| words::HF_BAD_ANSWER.to_owned())?;
    let j = judge(&l);
    if let Some(why) = &j.why_not {
        return Err(words::not_usable(repo, why));
    }
    let (Some(onnx), Some(_)) = (j.onnx.clone(), j.bytes) else {
        return Err(words::HF_BAD_ANSWER.to_owned());
    };
    let listed = |name: &str| l.files.iter().find(|f| f.name == name);
    // The small files are fetched, checked against the listed size and
    // hashed by Owlbum (Hugging Face lists hashes only for LFS files).
    let small = |name: &str| -> Result<(EntryFile, Vec<u8>), String> {
        let f = listed(name).ok_or_else(|| words::HF_BAD_ANSWER.to_owned())?;
        let bytes = fetch_small(fetch, &file_url(repo, revision, name), MAX_JSON).map_err(|e| {
            if e == SmallError::TooLarge {
                words::not_usable(repo, &words::file_too_large(name))
            } else {
                failed(e, Some(repo))
            }
        })?;
        if f.size.is_some_and(|s| s != bytes.len() as u64) {
            return Err(words::not_usable(repo, &words::file_changed(name)));
        }
        let file = EntryFile {
            path: name.to_owned(),
            bytes: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
        };
        Ok((file, bytes))
    };
    // A large file is pinned to the SHA-256 Hugging Face lists for it.
    let lfs = |name: &str| -> Result<EntryFile, String> {
        let f = listed(name).ok_or_else(|| words::HF_BAD_ANSWER.to_owned())?;
        Ok(EntryFile {
            path: name.to_owned(),
            bytes: f.size.unwrap_or(0),
            sha256: f.sha256.clone().unwrap_or_default(),
        })
    };
    let mut entry = Entry {
        id: model_id(repo, revision),
        repo: repo.to_owned(),
        revision: revision.to_owned(),
        licence: l.licence.clone().unwrap_or_default(),
        onnx: onnx.clone(),
        files: Vec::new(),
        labels: 0,
        threshold: classify::SPECIES_THRESHOLD,
        kind: j.kind,
        text_onnx: None,
        min_cosine: None,
        source: Source::Hub,
    };
    if j.kind == Kind::Clip {
        let text = j
            .text_onnx
            .clone()
            .ok_or_else(|| words::HF_BAD_ANSWER.to_owned())?;
        let (tok, bytes) = small(TOKENIZER)?;
        if !tokenizer_usable(&bytes) {
            return Err(words::not_usable(repo, words::WHY_BAD_TOKENIZER));
        }
        entry.files = vec![tok, lfs(&onnx)?, lfs(&text)?];
        entry.labels = zeroshot::list().len() as u32;
        entry.threshold = zeroshot::SHARE_THRESHOLD;
        entry.text_onnx = Some(text);
        entry.min_cosine = Some(zeroshot::COSINE_FLOOR);
        return Ok(entry);
    }
    let mut texts = Vec::new();
    for name in [CONFIG, PREPROCESSOR] {
        if listed(name).is_none() {
            continue;
        }
        let (file, bytes) = small(name)?;
        entry.files.push(file);
        texts.push(json(&bytes).map_err(|_| words::not_usable(repo, words::WHY_NO_CONFIG))?);
    }
    let labels = if j.kind == Kind::Detector {
        let pre = texts
            .get(1)
            .ok_or_else(|| words::not_usable(repo, "the detector has no picture settings"))?;
        entry.threshold = super::detect::THRESHOLD;
        super::detect::parse(&texts[0], pre).map(|s| s.labels.len())
    } else {
        classify::parse(&texts[0], texts.get(1)).map(|s| s.labels.len())
    }
    .map_err(|r| words::not_usable(repo, &r))?;
    for name in j.files.iter().filter(|n| external_data(&onnx, n)) {
        entry.files.push(lfs(name)?);
    }
    entry.files.push(lfs(&onnx)?);
    entry.labels = labels as u32;
    Ok(entry)
}

/// True when `bytes` is a tokenizer.json the tokenizers library reads and
/// that has CLIP's end token. Reading it runs nothing.
pub fn tokenizer_usable(bytes: &[u8]) -> bool {
    tokenizers::Tokenizer::from_bytes(bytes).is_ok_and(|t| t.token_to_id("<|endoftext|>").is_some())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tagging::download::{FetchError, Response};
    use std::collections::HashMap;
    use std::sync::Mutex;

    pub(crate) const BIRD: &str = "chriamue/bird-species-classifier";
    pub(crate) const BIRD_REV: &str = "c8b211833491b1032250462c2b7e53e02f4de336";

    pub(crate) fn fixture(name: &str) -> Vec<u8> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/tagging/hf_fixtures")
            .join(name);
        std::fs::read(path).unwrap()
    }

    /// Serves recorded API answers by URL; anything else is 404, or no
    /// answer at all when offline.
    #[derive(Default)]
    pub(crate) struct ApiFetch {
        pub answers: Mutex<HashMap<String, (u16, Vec<u8>)>>,
        pub offline: bool,
        pub log: Mutex<Vec<String>>,
    }

    impl ApiFetch {
        pub(crate) fn detector() -> Self {
            let f = Self::default();
            let repo = super::super::detect::REPO;
            let revision = super::super::detect::REVISION;
            f.answer(&info_url(repo, revision), 200, fixture("dfine_info.json"));
            f.answer(
                &file_url(repo, revision, CONFIG),
                200,
                fixture("dfine_config.json"),
            );
            f.answer(
                &file_url(repo, revision, PREPROCESSOR),
                200,
                fixture("dfine_preprocessor.json"),
            );
            f
        }

        /// The recorded bird search and the bird classifier's files.
        pub(crate) fn bird() -> Self {
            let f = Self::default();
            f.answer(&search_url("bird"), 200, fixture("search_bird.json"));
            f.answer(&info_url(BIRD, BIRD_REV), 200, fixture("info_bird.json"));
            f.answer(
                &file_url(BIRD, BIRD_REV, CONFIG),
                200,
                fixture("bird_config.json"),
            );
            f.answer(
                &file_url(BIRD, BIRD_REV, PREPROCESSOR),
                200,
                fixture("bird_preprocessor_config.json"),
            );
            f
        }

        pub(crate) fn answer(&self, url: &str, status: u16, body: Vec<u8>) {
            self.answers
                .lock()
                .unwrap()
                .insert(url.to_owned(), (status, body));
        }
    }

    impl Fetch for ApiFetch {
        fn get(&self, url: &str, _range: Option<u64>) -> Result<Response, FetchError> {
            self.log.lock().unwrap().push(url.to_owned());
            if self.offline {
                return Err(FetchError::Unreachable("offline".into()));
            }
            let (status, body) = self
                .answers
                .lock()
                .unwrap()
                .get(url)
                .cloned()
                .unwrap_or((404, Vec::new()));
            Ok(Response {
                status,
                headers: Vec::new(),
                body: Box::new(std::io::Cursor::new(body)),
            })
        }
    }

    fn found() -> Vec<(Listing, Judgement)> {
        results_of(&serde_json::from_slice(&fixture("search_bird.json")).unwrap())
    }

    #[test]
    fn a_dfine_pin_has_detector_defaults_and_the_checked_original_licence() {
        let f = ApiFetch::detector();
        let e = pin(
            &f,
            super::super::detect::REPO,
            super::super::detect::REVISION,
        )
        .unwrap();
        assert_eq!(e.kind, Kind::Detector);
        assert_eq!(e.labels, 80);
        assert_eq!(e.threshold, 0.5);
        assert_eq!(e.licence, "apache-2.0");
        assert_eq!(e.files.iter().map(|f| f.bytes).sum::<u64>(), 41_542_297);
        let mut info: Value = serde_json::from_slice(&fixture("dfine_info.json")).unwrap();
        info["sha"] = "0".repeat(40).into();
        let other = listing(&info).unwrap();
        assert!(
            other.licence.is_none(),
            "the fallback is for the verified pin only"
        );
        assert_eq!(
            judge(&other).why_not.as_deref(),
            Some(words::WHY_NO_LICENCE)
        );
    }

    fn why(repo: &str) -> Option<String> {
        found()
            .into_iter()
            .find(|(l, _)| l.repo == repo)
            .unwrap()
            .1
            .why_not
    }

    #[test]
    fn names_and_urls_are_checked_and_encoded() {
        assert!(valid_repo(BIRD));
        assert!(valid_repo("Org_1/model.v2"));
        for bad in [
            "bird", "a/b/c", "../x", "a/..", "a/ b", "a/b?x=1", "/b", "a/", ".a/b",
        ] {
            assert!(!valid_repo(bad), "{bad}");
        }
        assert!(valid_revision(BIRD_REV));
        assert!(!valid_revision("main"));
        assert_eq!(search_text("  b "), None);
        assert_eq!(search_text(" owl "), Some("owl".into()));
        let url = search_url("blue jay&x=1");
        assert!(url.starts_with("https://huggingface.co/api/models?search=blue%20jay%26x%3D1&"));
        assert!(url.contains("pipeline_tag=image-classification") && url.contains("filter=onnx"));
        assert!(crate::tagging::hosts::allowed(&url).is_ok());
        assert_eq!(
            info_url(BIRD, BIRD_REV),
            format!("https://huggingface.co/api/models/{BIRD}/revision/{BIRD_REV}?blobs=true")
        );
        assert_eq!(
            model_id(BIRD, BIRD_REV),
            "hf-chriamue-bird-species-classifier-c8b21183"
        );
    }

    #[test]
    fn the_filter_reads_the_recorded_search() {
        let all = found();
        assert_eq!(all.len(), 30);
        assert_eq!(why("chriamue/bird-species-classifier"), None);
        assert_eq!(why("dennisjooo/Birds-Classifier-EfficientNetB2"), None);
        // A CC-BY-NC model is usable: its licence is stated and shown.
        assert_eq!(why("warden123/BirdTrace-FastViT-MA36-10K"), None);
        assert_eq!(
            why("dima806/bird_species_image_detection").as_deref(),
            Some(words::WHY_NO_ONNX)
        );
        assert_eq!(
            why("birder-project/resnet_v2_50_inat21").as_deref(),
            Some(words::WHY_NO_ONNX)
        );
        let (l, j) = all.into_iter().find(|(l, _)| l.repo == BIRD).unwrap();
        assert_eq!(l.licence.as_deref(), Some("mit"));
        assert_eq!(j.onnx.as_deref(), Some("onnx/model.onnx"));
        assert_eq!(j.files, [CONFIG, PREPROCESSOR, "onnx/model.onnx"]);
        assert_eq!(j.bytes, None, "a search result lists no sizes");
    }

    #[test]
    fn the_filter_gives_each_reason() {
        let info: Value = serde_json::from_slice(&fixture("info_bird.json")).unwrap();
        let base = listing(&info).unwrap();
        let j = judge(&base);
        assert_eq!(j.why_not, None);
        assert_eq!(j.bytes, Some(32_307 + 568 + 33_741_738));
        let with = |f: &dyn Fn(&mut Listing)| {
            let mut l = base.clone();
            f(&mut l);
            judge(&l).why_not
        };
        assert_eq!(with(&|l| l.gated = true).as_deref(), Some(words::WHY_GATED));
        assert_eq!(
            with(&|l| l.pipeline = Some("text-generation".into())).as_deref(),
            Some(words::WHY_NOT_CLASSIFIER)
        );
        assert_eq!(
            with(&|l| l.files.retain(|f| !f.name.ends_with(".onnx"))).as_deref(),
            Some(words::WHY_NO_ONNX)
        );
        assert_eq!(
            with(&|l| l.files.retain(|f| f.name != CONFIG)).as_deref(),
            Some(words::WHY_NO_CONFIG)
        );
        // An external data file is downloaded beside the ONNX file (issue
        // 310), pinned by its checksum; another file named after it is not
        // one Owlbum knows.
        let data = |sha256: Option<String>| Sibling {
            name: "onnx/model.onnx_data".into(),
            size: Some(1_000),
            sha256,
        };
        let mut with_data = base.clone();
        with_data.files.push(data(Some("a".repeat(64))));
        let j = judge(&with_data);
        assert_eq!(j.why_not, None);
        assert_eq!(j.bytes, Some(32_307 + 568 + 33_741_738 + 1_000));
        assert_eq!(
            j.files,
            [
                CONFIG,
                PREPROCESSOR,
                "onnx/model.onnx_data",
                "onnx/model.onnx"
            ]
        );
        assert_eq!(
            with(&|l| l.files.push(data(None))).as_deref(),
            Some(words::WHY_NO_CHECKSUM)
        );
        assert_eq!(
            with(&|l| l.files.push(Sibling {
                name: "onnx/model.onnx.bak".into(),
                size: Some(1),
                sha256: None
            }))
            .as_deref(),
            Some(words::WHY_EXTERNAL_DATA)
        );
        assert_eq!(
            with(&|l| l.licence = None).as_deref(),
            Some(words::WHY_NO_LICENCE)
        );
        assert_eq!(
            with(&|l| {
                for f in &mut l.files {
                    f.size = f.size.map(|s| s * 80);
                }
            }),
            Some(words::why_too_large("2.7 GB", "2.0 GB"))
        );
        assert_eq!(
            with(&|l| {
                for f in &mut l.files {
                    f.sha256 = None;
                }
            })
            .as_deref(),
            Some(words::WHY_NO_CHECKSUM)
        );
    }

    #[test]
    fn a_search_looks_up_sizes_and_puts_usable_models_first() {
        let fetch = ApiFetch::bird();
        let r = search(&fetch, " bird ", &|repo| repo == BIRD).unwrap();
        assert_eq!(r.models.len(), 30);
        let first = &r.models[0];
        assert_eq!(first.repo, BIRD);
        assert!(first.added);
        assert_eq!(first.bytes, Some(33_774_613));
        let usable = r.models.iter().take_while(|m| m.why_not.is_none()).count();
        assert_eq!(usable, 3);
        assert!(r.models[usable..].iter().all(|m| m.why_not.is_some()));
        // The three searches (the extra pipelines find nothing here), then
        // sizes for the usable ones only.
        let log = fetch.log.lock().unwrap().clone();
        assert_eq!(log.len(), 6, "{log:?}");
        assert_eq!(log[1], zero_shot_url("bird"));
        assert_eq!(log[2], search_url_for("bird", "object-detection"));
    }

    #[test]
    fn search_failures_are_sentences() {
        let fetch = ApiFetch {
            offline: true,
            ..ApiFetch::default()
        };
        assert_eq!(
            search(&fetch, "bird", &|_| false).unwrap_err(),
            words::UNREACHABLE
        );
        assert_eq!(
            search(&fetch, "b", &|_| false).unwrap_err(),
            words::SEARCH_TOO_SHORT
        );
        let fetch = ApiFetch::default();
        fetch.answer(&search_url("bird"), 503, Vec::new());
        assert_eq!(
            search(&fetch, "bird", &|_| false).unwrap_err(),
            words::hf_answered(503)
        );
        fetch.answer(&search_url("bird"), 200, b"<html>".to_vec());
        assert_eq!(
            search(&fetch, "bird", &|_| false).unwrap_err(),
            words::HF_BAD_ANSWER
        );
    }

    #[test]
    fn model_links_accept_hub_repositories_and_reject_other_destinations() {
        for (source, reference) in [
            ("owner/model", "main"),
            ("https://huggingface.co/owner/model/", "main"),
            ("hf.co/owner/model/tree/release-1", "release-1"),
            (
                "https://huggingface.co/owner/model/blob/main/config.json?download=true",
                "main",
            ),
        ] {
            assert_eq!(
                model_link(source).unwrap(),
                ("owner/model".into(), reference.into())
            );
        }
        for source in [
            "https://evil.example/owner/model",
            "https://huggingface.co.evil/owner/model",
            "https://huggingface.co/datasets/owner/model",
            "https://hf.co/spaces/owner/model",
            "https://user@huggingface.co/owner/model",
            "http://huggingface.co/owner/model",
            "owner/model/tree/..",
            "../model",
            "owner/model/not-a-ref",
            "owner/model/tree/",
        ] {
            assert!(model_link(source).is_err(), "{source}");
        }
    }

    #[test]
    fn inspecting_a_pinned_link_reads_no_weights() {
        let fetch = ApiFetch::bird();
        let e = inspect(
            &fetch,
            &format!("https://huggingface.co/{BIRD}/tree/{BIRD_REV}"),
        )
        .unwrap();
        assert_eq!(e.revision, BIRD_REV);
        assert!(
            fetch
                .log
                .lock()
                .unwrap()
                .iter()
                .all(|url| !url.ends_with(".onnx"))
        );
    }

    #[test]
    fn add_pins_the_commit_and_every_files_hash() {
        let fetch = ApiFetch::bird();
        let e = pin(&fetch, BIRD, BIRD_REV).unwrap();
        assert_eq!(e.id, "hf-chriamue-bird-species-classifier-c8b21183");
        assert_eq!(e.licence, "mit");
        assert_eq!(e.onnx, "onnx/model.onnx");
        assert_eq!(e.labels, 525);
        let files: Vec<(&str, u64, &str)> = e
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.bytes, f.sha256.as_str()))
            .collect();
        assert_eq!(
            files,
            [
                (
                    CONFIG,
                    32_307,
                    "c0e5dcd2132ca2bb1e25c2b6d5bddee5201418307fda9d7cfe063600729afeb4"
                ),
                (
                    PREPROCESSOR,
                    568,
                    "e3902c9a869edcc79488457af8e5db1f95ca75df61055ca105cf1447117ee0f8"
                ),
                (
                    "onnx/model.onnx",
                    33_741_738,
                    "09b950b371030de9003824baa66457f2e8fc4f96fe87a34cc4c3b242b2864d8b"
                ),
            ]
        );
    }

    #[test]
    fn add_refuses_what_cannot_run() {
        let fetch = ApiFetch::bird();
        assert_eq!(pin(&fetch, "bird", BIRD_REV).unwrap_err(), words::BAD_REPO);
        assert_eq!(pin(&fetch, BIRD, "main").unwrap_err(), words::BAD_REPO);
        let other = "c8b211833491b1032250462c2b7e53e02f4de337";
        assert_eq!(
            pin(&fetch, BIRD, other).unwrap_err(),
            words::hf_no_model(BIRD)
        );
        // Labels that are numbers are found when the config is read.
        let mut cfg: Value = serde_json::from_slice(&fixture("bird_config.json")).unwrap();
        let ids: serde_json::Map<String, Value> = (0..525)
            .map(|i| (i.to_string(), Value::from(format!("{}", 1000 + i))))
            .collect();
        cfg["id2label"] = Value::Object(ids);
        let bytes = serde_json::to_vec(&cfg).unwrap();
        let mut info: Value = serde_json::from_slice(&fixture("info_bird.json")).unwrap();
        for s in info["siblings"].as_array_mut().unwrap() {
            if s["rfilename"] == CONFIG {
                s["size"] = Value::from(bytes.len());
            }
        }
        fetch.answer(
            &info_url(BIRD, BIRD_REV),
            200,
            serde_json::to_vec(&info).unwrap(),
        );
        fetch.answer(&file_url(BIRD, BIRD_REV, CONFIG), 200, bytes);
        assert_eq!(
            pin(&fetch, BIRD, BIRD_REV).unwrap_err(),
            words::not_usable(BIRD, "its labels are numbers, not names")
        );
        // A config of another size than listed is refused.
        fetch.answer(&file_url(BIRD, BIRD_REV, CONFIG), 200, b"{}".to_vec());
        assert_eq!(
            pin(&fetch, BIRD, BIRD_REV).unwrap_err(),
            words::not_usable(BIRD, &words::file_changed(CONFIG))
        );
    }

    pub(crate) const BIOCLIP: &str = "jsteinshouer/trail-bingo-bioclip-onnx";
    pub(crate) const BIOCLIP_REV: &str = "25d50dd481d6a748ce78c8bc513a420bf7d3d279";

    /// A tokenizer.json the tokenizers library reads, with CLIP's end token.
    pub(crate) fn tiny_tokenizer() -> Vec<u8> {
        br#"{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,"pre_tokenizer":{"type":"Whitespace"},"post_processor":null,"decoder":null,"model":{"type":"WordLevel","vocab":{"<|endoftext|>":0,"a":1},"unk_token":"<|endoftext|>"}}"#.to_vec()
    }

    impl ApiFetch {
        /// The recorded BioCLIP searches and the BioCLIP export's files,
        /// with a small stand-in for its 2 MB tokenizer.json.
        pub(crate) fn bioclip() -> Self {
            let f = Self::default();
            f.answer(&search_url("bioclip"), 200, fixture("search_bioclip.json"));
            f.answer(
                &zero_shot_url("bioclip"),
                200,
                fixture("search_bioclip_zero_shot.json"),
            );
            let tok = tiny_tokenizer();
            let mut info: Value = serde_json::from_slice(&fixture("info_bioclip.json")).unwrap();
            for s in info["siblings"].as_array_mut().unwrap() {
                if s["rfilename"] == TOKENIZER {
                    s["size"] = Value::from(tok.len());
                }
            }
            f.answer(
                &info_url(BIOCLIP, BIOCLIP_REV),
                200,
                serde_json::to_vec(&info).unwrap(),
            );
            f.answer(&file_url(BIOCLIP, BIOCLIP_REV, TOKENIZER), 200, tok);
            f
        }
    }

    #[test]
    fn the_search_finds_clip_models_and_judges_their_layout() {
        let fetch = ApiFetch::bioclip();
        let r = search(&fetch, "bioclip", &|_| false).unwrap();
        let usable: Vec<&str> = r
            .models
            .iter()
            .filter(|m| m.why_not.is_none())
            .map(|m| m.repo.as_str())
            .collect();
        // The LepiNet classifier passes as far as a search can tell (its
        // size lookup has no recorded answer here).
        assert_eq!(usable, ["gmougeot/lepinet-bioclip2-vitl14", BIOCLIP]);
        assert_eq!(r.models.len(), 10, "both lists, each repository once");
        let why = |repo: &str| {
            r.models
                .iter()
                .find(|m| m.repo == repo)
                .unwrap()
                .why_not
                .clone()
        };
        // Image encoders without a text encoder cannot embed the list.
        assert_eq!(
            why("mahan-ym/bioclip-2-quantized").as_deref(),
            Some(words::WHY_NO_ENCODERS)
        );
        assert_eq!(
            why("DrayPrescot/bioclip2-onnx").as_deref(),
            Some(words::WHY_NO_ENCODERS)
        );
        assert_eq!(
            why("m3r1al/naturalist-bioclip-v1").as_deref(),
            Some(words::WHY_NO_ONNX)
        );
        let m = r.models.iter().find(|m| m.repo == BIOCLIP).unwrap();
        assert_eq!(
            m.bytes,
            Some(172_899_543 + 127_573_460 + tiny_tokenizer().len() as u64)
        );
        assert_eq!(m.licence.as_deref(), Some("mit"));
    }

    #[test]
    fn the_clip_filter_gives_each_reason() {
        let info: Value = serde_json::from_slice(&fixture("info_bioclip.json")).unwrap();
        let base = listing(&info).unwrap();
        let j = judge(&base);
        assert_eq!(j.why_not, None);
        assert_eq!(j.kind, Kind::Clip);
        assert_eq!(j.onnx.as_deref(), Some("image_encoder_fp16.onnx"));
        assert_eq!(j.text_onnx.as_deref(), Some("text_encoder_fp16.onnx"));
        assert_eq!(
            j.files,
            [
                TOKENIZER,
                "image_encoder_fp16.onnx",
                "text_encoder_fp16.onnx"
            ]
        );
        let with = |f: &dyn Fn(&mut Listing)| {
            let mut l = base.clone();
            f(&mut l);
            judge(&l).why_not
        };
        assert_eq!(
            with(&|l| l.files.retain(|f| !f.name.starts_with("text"))).as_deref(),
            Some(words::WHY_NO_ENCODERS)
        );
        assert_eq!(
            with(&|l| l.files.retain(|f| f.name != TOKENIZER)).as_deref(),
            Some(words::WHY_NO_TOKENIZER)
        );
        assert_eq!(
            with(&|l| l.files.push(Sibling {
                name: "text_encoder_fp16.onnx.data".into(),
                size: Some(1),
                sha256: None
            }))
            .as_deref(),
            Some(words::WHY_EXTERNAL_DATA)
        );
        assert_eq!(
            with(&|l| {
                for f in &mut l.files {
                    f.size = f.size.map(|s| s * 7);
                }
            }),
            Some(words::why_too_large("2.1 GB", "2.0 GB"))
        );
        // The smallest of several encoders is taken.
        let mut l = base.clone();
        l.files.push(Sibling {
            name: "image_encoder_fp32.onnx".into(),
            size: Some(345_000_000),
            sha256: Some("a".repeat(64)),
        });
        assert_eq!(judge(&l).onnx.as_deref(), Some("image_encoder_fp16.onnx"));
    }

    #[test]
    fn add_pins_a_clip_model_with_the_species_list() {
        let fetch = ApiFetch::bioclip();
        let e = pin(&fetch, BIOCLIP, BIOCLIP_REV).unwrap();
        assert_eq!(e.kind, Kind::Clip);
        assert_eq!(e.id, "hf-jsteinshouer-trail-bingo-bioclip-onnx-25d50dd4");
        assert_eq!(e.onnx, "image_encoder_fp16.onnx");
        assert_eq!(e.text_onnx.as_deref(), Some("text_encoder_fp16.onnx"));
        assert_eq!(e.labels as usize, zeroshot::list().len());
        assert_eq!(e.threshold, zeroshot::SHARE_THRESHOLD);
        assert_eq!(e.min_cosine, Some(zeroshot::COSINE_FLOOR));
        let paths: Vec<&str> = e.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                TOKENIZER,
                "image_encoder_fp16.onnx",
                "text_encoder_fp16.onnx"
            ]
        );
        assert_eq!(
            e.files[0].sha256,
            sha256_hex(&tiny_tokenizer()),
            "the tokenizer is hashed by Owlbum"
        );
        assert_eq!(
            e.files[1].sha256,
            "5758de50beec26ac65a4fbd9cdcafe09a968bd2ba0183898c63f0ecfa0687bc3"
        );
        assert_eq!(e.files[2].bytes, 127_573_460);
        // A tokenizer.json the library cannot read is refused at Add.
        fetch.answer(
            &file_url(BIOCLIP, BIOCLIP_REV, TOKENIZER),
            200,
            vec![b'x'; tiny_tokenizer().len()],
        );
        assert_eq!(
            pin(&fetch, BIOCLIP, BIOCLIP_REV).unwrap_err(),
            words::not_usable(BIOCLIP, words::WHY_BAD_TOKENIZER)
        );
    }
}
