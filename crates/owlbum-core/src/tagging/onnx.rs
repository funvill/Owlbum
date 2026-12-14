//! The real backend (docs/07-tagging.md, "The runtime"): Florence-2 and
//! CLIP on ONNX Runtime through `ort`, with `tokenizers` for text. It is
//! given a folder of local files and never touches the network.
//!
//! ONNX Runtime is Microsoft's own library, loaded at run time by its full
//! path ([`set_library`]); see "Packaging". The prototype (#52) chose to
//! drive `ort` directly rather than through `usls`.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use image::RgbImage;
use image::imageops::FilterType;
use ort::environment::Environment;
use ort::session::{RunOptions, Session};
use ort::value::Tensor;
use tokenizers::Tokenizer;

use super::backend::{BackendError, Deadline, TagBackend, TagImage, TextEmbedder, Words};
use super::catalogue::{Family, ModelChoice};
use super::classify::{self, Spec};
use super::results::{self, Classified, Described, KeywordScore, Keyworded, Scoring};
use super::second_look::{self, Verdict};
use super::vocabulary::VOCABULARY;
use super::zeroshot;
use super::{detect, sface, yunet};
use crate::regions::{Found, Rect};

static LIBRARY: OnceLock<PathBuf> = OnceLock::new();
/// `<app data>/runtime`, where a downloaded library goes.
static DOWNLOADED: OnceLock<PathBuf> = OnceLock::new();
/// Set once the library was found and started (or failed to start).
static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
static STARTING: Mutex<()> = Mutex::new(());
static VERSION: OnceLock<String> = OnceLock::new();

/// The loaded ONNX Runtime's version, such as `1.31.1`; None until the
/// library has loaded (at the first model load). The About box lists it
/// (docs/07-tagging.md, "Packaging").
pub fn loaded_version() -> Option<String> {
    VERSION.get().cloned()
}

/// The version in ONNX Runtime's build info, which reads like `ORT Build
/// Info: git-branch=rel-1.31.1, git-commit-id=…`; the whole line when it
/// names no release branch.
fn version_of(info: &str) -> String {
    info.split([',', ' '])
        .find_map(|part| part.trim().strip_prefix("git-branch=rel-"))
        .map_or_else(|| info.trim().to_owned(), str::to_owned)
}

/// Names the ONNX Runtime library file to load. Only the first call counts.
pub fn set_library(path: PathBuf) {
    let _ = LIBRARY.set(path);
}

/// The platform's file name for the library.
pub const LIBRARY_FILE: &str = if cfg!(windows) {
    "onnxruntime.dll"
} else {
    "libonnxruntime.so"
};

/// The library in a folder (the program's resource folder, where the
/// installers put it; docs/08-desktop-and-release.md, "Bundle
/// configuration"), when it is there.
pub fn library_in(dir: &Path) -> Option<PathBuf> {
    let path = dir.join(LIBRARY_FILE);
    path.is_file().then_some(path)
}

/// Names the folder a downloaded library goes in (`<app data>/runtime`;
/// docs/07-tagging.md, "Downloading the runtime"). Only the first call
/// counts.
pub fn set_downloaded_dir(dir: PathBuf) {
    let _ = DOWNLOADED.set(dir);
}

/// The library: the one set, else `OWLBUM_ORT_DYLIB`, else the platform's
/// file name next to the program, else the downloaded one. When none is
/// there, the one next to the program (for the message).
fn library() -> Result<PathBuf, String> {
    if let Some(p) = LIBRARY.get() {
        return Ok(p.clone());
    }
    if let Some(p) = std::env::var_os("OWLBUM_ORT_DYLIB") {
        return Ok(PathBuf::from(p));
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let beside = exe.with_file_name(LIBRARY_FILE);
    if beside.is_file() {
        return Ok(beside);
    }
    Ok(DOWNLOADED
        .get()
        .and_then(|dir| library_in(dir))
        .unwrap_or(beside))
}

/// True when the library file is where tagging looks for it.
pub fn library_found() -> bool {
    library().is_ok_and(|p| p.is_file())
}

/// Starts ONNX Runtime once; the reason when it cannot start. A library
/// that is not there is looked for again next time, so a download can
/// put it there.
pub fn environment() -> Result<&'static Environment, String> {
    if let Some(env) = ENV.get() {
        return env.as_ref().map_err(Clone::clone);
    }
    let _one = STARTING.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(env) = ENV.get() {
        return env.as_ref().map_err(Clone::clone);
    }
    let path = library()?;
    if !path.is_file() {
        return Err(format!("{} was not found", path.display()));
    }
    ENV.get_or_init(|| {
        let env = ort::init_from(&path)
            .map_err(|e| e.to_string())?
            .with_name("owlbum")
            .with_telemetry(false)
            .build()
            .map_err(|e| e.to_string())?;
        let version = version_of(ort::info());
        tracing::info!(target: "tagging", "ONNX Runtime {version} loaded from {}", path.display());
        let _ = VERSION.set(version);
        Ok(env)
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// `max(1, floor(logical processors / 2))`.
pub fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1))
}

fn load_err(what: impl std::fmt::Display) -> BackendError {
    BackendError::Load(what.to_string())
}

fn session(dir: &Path, file: &str, threads: usize) -> Result<Session, BackendError> {
    let env = environment().map_err(load_err)?;
    Session::builder(env)
        .map_err(load_err)?
        .with_intra_threads(threads)
        .map_err(load_err)?
        .with_inter_threads(1)
        .map_err(load_err)?
        .with_parallel_execution(false)
        .map_err(load_err)?
        .commit_from_file(dir.join(file))
        .map_err(|e| load_err(format!("{file}: {e}")))
}

fn tokenizer(dir: &Path) -> Result<Tokenizer, BackendError> {
    Tokenizer::from_file(dir.join("tokenizer.json"))
        .map_err(|e| load_err(format!("tokenizer.json: {e}")))
}

fn read_json(dir: &Path, file: &str) -> Result<serde_json::Value, BackendError> {
    let bytes = std::fs::read(dir.join(file)).map_err(|e| load_err(format!("{file}: {e}")))?;
    serde_json::from_slice(&bytes).map_err(|e| load_err(format!("{file}: {e}")))
}

/// Ends the runs of one task when its deadline passes, through ONNX
/// Runtime's run options (step 2 of "Timeouts").
struct Watchdog {
    options: Arc<RunOptions>,
    done: Arc<AtomicBool>,
}

impl Watchdog {
    fn start(deadline: &Deadline) -> Result<Self, BackendError> {
        let options = Arc::new(RunOptions::new().map_err(lost)?);
        let done = Arc::new(AtomicBool::new(false));
        let (o, d, dl) = (Arc::clone(&options), Arc::clone(&done), deadline.clone());
        std::thread::Builder::new()
            .name("owlbum-tag-watchdog".into())
            .spawn(move || {
                while !d.load(Ordering::Relaxed) {
                    if dl.expired() {
                        let _ = o.terminate();
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            })
            .map_err(lost)?;
        Ok(Self { options, done })
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
    }
}

/// A run's error: a timeout when the deadline passed, else lost.
fn run_err(deadline: &Deadline) -> impl Fn(ort::Error) -> BackendError + '_ {
    move |e| {
        if deadline.expired() {
            BackendError::Timeout
        } else {
            BackendError::Lost(e.to_string())
        }
    }
}

fn lost(e: impl std::fmt::Display) -> BackendError {
    BackendError::Lost(e.to_string())
}

/// An owned copy of an output tensor.
struct Owned {
    shape: Vec<i64>,
    data: Vec<f32>,
}

impl Owned {
    fn tensor(&self) -> Result<Tensor<f32>, BackendError> {
        Tensor::from_array((self.shape.clone(), self.data.clone())).map_err(lost)
    }
}

fn extract(outputs: &ort::session::SessionOutputs<'_>, name: &str) -> Result<Owned, BackendError> {
    let value = outputs
        .get(name)
        .ok_or_else(|| BackendError::Lost(format!("no output {name}")))?;
    let (shape, data) = value.try_extract_tensor::<f32>().map_err(lost)?;
    Ok(Owned {
        shape: shape.iter().copied().collect(),
        data: data.to_vec(),
    })
}

/// How a model wants its picture: size, crop, mean and spread.
#[derive(Debug, Clone)]
struct Preprocess {
    /// Florence-2 squashes to this; CLIP resizes the shorter side to it.
    width: u32,
    height: u32,
    /// CLIP: crop the centre to this square.
    crop: Option<u32>,
    mean: [f32; 3],
    std: [f32; 3],
}

impl Preprocess {
    fn read(dir: &Path, family: Family) -> Result<Self, BackendError> {
        let c = read_json(dir, "preprocessor_config.json")?;
        let triple = |key: &str| -> Result<[f32; 3], BackendError> {
            let v: Vec<f32> = c[key]
                .as_array()
                .ok_or_else(|| load_err(format!("preprocessor_config.json has no {key}")))?
                .iter()
                .filter_map(|x| x.as_f64().map(|f| f as f32))
                .collect();
            v.try_into()
                .map_err(|_| load_err(format!("preprocessor_config.json: bad {key}")))
        };
        let num = |v: &serde_json::Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
        let (width, height, crop) = match family {
            Family::Clip => {
                let edge = num(&c["size"]["shortest_edge"]).unwrap_or(224);
                let crop = num(&c["crop_size"]["height"]).unwrap_or(edge);
                (edge, edge, Some(crop))
            }
            _ => (
                num(&c["size"]["width"]).unwrap_or(768),
                num(&c["size"]["height"]).unwrap_or(768),
                None,
            ),
        };
        Ok(Self {
            width,
            height,
            crop,
            mean: triple("image_mean")?,
            std: triple("image_std")?,
        })
    }

    /// The picture as a `[1, 3, h, w]` tensor's numbers, and its shape.
    fn tensor(&self, rgb: &RgbImage) -> (Vec<i64>, Vec<f32>) {
        let img = match self.crop {
            Some(crop) => {
                let (w, h) = rgb.dimensions();
                let s = self.width as f32 / w.min(h).max(1) as f32;
                let nw = ((w as f32 * s).round() as u32).max(crop);
                let nh = ((h as f32 * s).round() as u32).max(crop);
                let resized = image::imageops::resize(rgb, nw, nh, FilterType::CatmullRom);
                image::imageops::crop_imm(&resized, (nw - crop) / 2, (nh - crop) / 2, crop, crop)
                    .to_image()
            }
            None => image::imageops::resize(rgb, self.width, self.height, FilterType::CatmullRom),
        };
        let (w, h) = img.dimensions();
        let plane = (w * h) as usize;
        let mut data = vec![0f32; plane * 3];
        for (i, px) in img.pixels().enumerate() {
            for c in 0..3 {
                data[c * plane + i] = (f32::from(px[c]) / 255.0 - self.mean[c]) / self.std[c];
            }
        }
        (vec![1, 3, i64::from(h), i64::from(w)], data)
    }
}

// ---------------------------------------------------------------- CLIP --

/// A CLIP text encoder, shared with search and used to embed word lists.
/// The built-in CLIP exports take `input_ids` of any length and give
/// `text_embeds`; a custom export (BioCLIP) names its own input, fixes the
/// length (77 when free) and may take one text at a time.
pub struct ClipText {
    session: Mutex<Session>,
    tokenizer: Tokenizer,
    input: String,
    /// The output read: by name, or the first.
    output: Option<&'static str>,
    max_len: usize,
    /// Every text is cut or padded to `max_len` (a fixed input length).
    fixed: bool,
    one_at_a_time: bool,
    eos: i64,
    /// The last 32 search texts and their vectors.
    cache: Mutex<VecDeque<(String, Vec<f32>)>>,
}

fn end_token(tok: &Tokenizer) -> Result<i64, BackendError> {
    tok.token_to_id("<|endoftext|>")
        .map(i64::from)
        .ok_or_else(|| load_err("the tokenizer has no end token"))
}

impl ClipText {
    /// A built-in CLIP model's text model.
    fn open_builtin(dir: &Path, threads: usize) -> Result<Self, BackendError> {
        let tokenizer = tokenizer(dir)?;
        let eos = end_token(&tokenizer)?;
        Ok(Self {
            session: Mutex::new(session(dir, "onnx/text_model_quantized.onnx", threads)?),
            tokenizer,
            input: "input_ids".into(),
            output: Some("text_embeds"),
            max_len: zeroshot::TEXT_LEN,
            fixed: false,
            one_at_a_time: false,
            eos,
            cache: Mutex::new(VecDeque::new()),
        })
    }

    /// A custom CLIP model's text encoder, with the checks of
    /// docs/07-tagging.md ("Shapes, checked at load").
    fn open_custom(dir: &Path, file: &str, threads: usize) -> Result<Self, BackendError> {
        use ort::value::TensorElementType::{Float32, Int64};
        let tokenizer = tokenizer(dir)?;
        let eos = end_token(&tokenizer)?;
        let text = session(dir, file, threads)?;
        let (Some(ti), Some(to)) = (text.inputs().first(), text.outputs().first()) else {
            return Err(load_err("its text encoder has no input or no output"));
        };
        if text.inputs().len() != 1 || element(ti) != Some(Int64) || element(to) != Some(Float32) {
            return Err(load_err(
                "its text encoder does not take token ids and give float32 numbers",
            ));
        }
        let shape = dims(ti);
        let max_len = shape
            .get(1)
            .and_then(|l| usize::try_from(*l).ok())
            .filter(|l| *l > 1)
            .unwrap_or(zeroshot::TEXT_LEN);
        // A text encoder whose batch is fixed takes one text at a time.
        let one_at_a_time = shape.first().is_some_and(|b| *b > 0);
        let input = ti.name().to_owned();
        Ok(Self {
            session: Mutex::new(text),
            tokenizer,
            input,
            output: None,
            max_len,
            fixed: true,
            one_at_a_time,
            eos,
            cache: Mutex::new(VecDeque::new()),
        })
    }

    fn ids(&self, text: &str) -> Result<Vec<i64>, BackendError> {
        let enc = self.tokenizer.encode(text, true).map_err(lost)?;
        let mut ids: Vec<i64> = enc.get_ids().iter().map(|&i| i64::from(i)).collect();
        if self.fixed {
            return Ok(zeroshot::fit_ids(ids, self.max_len, self.eos));
        }
        if ids.len() > self.max_len {
            ids.truncate(self.max_len - 1);
            ids.push(self.eos);
        }
        Ok(ids)
    }

    /// Unit vectors of several texts, run as padded batches.
    fn embed_batch(
        &self,
        texts: &[&str],
        deadline: &Deadline,
    ) -> Result<Vec<Vec<f32>>, BackendError> {
        let ids: Vec<Vec<i64>> = texts
            .iter()
            .map(|t| self.ids(t))
            .collect::<Result<_, _>>()?;
        let size = if self.one_at_a_time {
            1
        } else {
            ids.len().max(1)
        };
        let mut out = Vec::with_capacity(ids.len());
        for group in ids.chunks(size) {
            let len = group.iter().map(Vec::len).max().unwrap_or(1);
            let mut flat = Vec::with_capacity(group.len() * len);
            for row in group {
                flat.extend_from_slice(row);
                // CLIP's text model reads the end token's place, the first
                // largest id; padding with the end token keeps that place.
                flat.extend(std::iter::repeat_n(self.eos, len - row.len()));
            }
            let input =
                Tensor::from_array((vec![group.len() as i64, len as i64], flat)).map_err(lost)?;
            let dog = Watchdog::start(deadline)?;
            let mut session = self.session.lock().unwrap_or_else(|p| p.into_inner());
            let o = session
                .run_with_options(ort::inputs![self.input.as_str() => input], &dog.options)
                .map_err(run_err(deadline))?;
            let data = match self.output {
                Some(name) => extract(&o, name)?.data,
                None => o[0].try_extract_tensor::<f32>().map_err(lost)?.1.to_vec(),
            };
            let dim = data.len() / group.len();
            if dim == 0 || data.len() != dim * group.len() {
                return Err(lost("the text encoder gave no vectors"));
            }
            out.extend(data.chunks(dim).map(|c| results::unit(c.to_vec())));
        }
        Ok(out)
    }

    /// The unit vectors of a list of prompts: from the cache named `stem`
    /// in the model's folder `dir`, or embedded (going on from what a
    /// stopped run left) and cached (issue 290).
    fn list(
        &self,
        dir: &Path,
        stem: &str,
        prompts: &[&str],
        dim: usize,
        deadline: &Deadline,
    ) -> Result<Vec<Vec<f32>>, BackendError> {
        let mut embed = |batch: &[&str]| -> Result<Vec<Vec<f32>>, BackendError> {
            let vs = self.embed_batch(batch, deadline)?;
            if vs.iter().any(|v| v.len() != dim) {
                return Err(load_err(format!(
                    "its text vectors are not {dim} long like its picture vectors"
                )));
            }
            Ok(vs)
        };
        // At least one batch each time, however slow the computer is, so a
        // list made in slices always gets further.
        let first = std::cell::Cell::new(None);
        let go_on = |done: usize| {
            deadline.check()?;
            let from = first.get().unwrap_or(done);
            first.set(Some(from));
            if done > from && deadline.pause_due() {
                return Err(BackendError::NotYet {
                    done,
                    total: prompts.len(),
                });
            }
            Ok(())
        };
        if zeroshot::read_cache(dir, stem, prompts.len(), dim).is_none() {
            tracing::info!(target: "tagging", "{stem}: embedding {} prompts", prompts.len());
        }
        zeroshot::vectors(dir, stem, prompts, dim, &mut embed, &go_on)
    }

    /// The unit vectors of own words ("a photo of {word}"), kept in memory
    /// only: own lists are short and change.
    fn own(&self, words: &[String], deadline: &Deadline) -> Result<Vec<Vec<f32>>, BackendError> {
        let mut vs = Vec::with_capacity(words.len());
        for batch in words.chunks(zeroshot::BATCH) {
            deadline.check()?;
            let prompts: Vec<String> = batch.iter().map(|w| format!("a photo of {w}")).collect();
            let prompts: Vec<&str> = prompts.iter().map(String::as_str).collect();
            vs.extend(self.embed_batch(&prompts, deadline)?);
        }
        Ok(vs)
    }
}

impl TextEmbedder for ClipText {
    fn embed(&self, text: &str, deadline: &Deadline) -> Result<Vec<f32>, BackendError> {
        if let Some((_, v)) = self
            .cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|(t, _)| t == text)
        {
            return Ok(v.clone());
        }
        let v = self
            .embed_batch(&[text], deadline)?
            .pop()
            .ok_or_else(|| lost("no vector"))?;
        let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        cache.push_back((text.to_owned(), v.clone()));
        if cache.len() > 32 {
            cache.pop_front();
        }
        Ok(v)
    }
}

/// The text prompts of the keyword list.
fn keyword_prompts() -> Vec<String> {
    VOCABULARY
        .iter()
        .map(|w| format!("a photo of {w}"))
        .collect()
}

/// The word lists a CLIP model has ready (issue 290): any model can match
/// any list once its text encoder has embedded it.
#[derive(Default)]
struct Lists {
    keywords: Option<Vec<Vec<f32>>>,
    species: Option<Vec<Vec<f32>>>,
    /// Taggers' own word lists, kept while the model is loaded.
    own: HashMap<Vec<String>, Vec<Vec<f32>>>,
}

/// How a model's text encoder is given the species list.
#[derive(Clone, Copy)]
enum SpeciesPrompt {
    /// BioCLIP's taxonomic text, cached under the name earlier versions
    /// gave it.
    Taxonomic,
    /// A general CLIP model's "a photo of a blue jay, a type of bird.".
    Plain,
}

impl Lists {
    fn ready(&self, words: &Words<'_>) -> bool {
        match words {
            Words::Keywords => self.keywords.is_some(),
            Words::Species => self.species.is_some(),
            Words::Own(own) => self.own.contains_key(*own),
        }
    }

    /// Embeds `words` with `text` unless it is ready; lists are cached in
    /// the model's folder `dir`.
    fn prepare(
        &mut self,
        text: &ClipText,
        dir: &Path,
        dim: usize,
        species: SpeciesPrompt,
        words: &Words<'_>,
        deadline: &Deadline,
    ) -> Result<(), BackendError> {
        if self.ready(words) {
            return Ok(());
        }
        match words {
            Words::Keywords => {
                let prompts = keyword_prompts();
                let prompts: Vec<&str> = prompts.iter().map(String::as_str).collect();
                let stem = zeroshot::prompts_stem(&prompts);
                self.keywords = Some(text.list(dir, &stem, &prompts, dim, deadline)?);
            }
            Words::Species => {
                let list = zeroshot::list();
                let vs = match species {
                    SpeciesPrompt::Taxonomic => {
                        let prompts: Vec<&str> = list.iter().map(|s| s.prompt.as_str()).collect();
                        text.list(dir, &zeroshot::species_stem(), &prompts, dim, deadline)?
                    }
                    SpeciesPrompt::Plain => {
                        let prompts: Vec<String> = list.iter().map(|s| s.clip_prompt()).collect();
                        let prompts: Vec<&str> = prompts.iter().map(String::as_str).collect();
                        text.list(dir, zeroshot::plain_species_stem(), &prompts, dim, deadline)?
                    }
                };
                self.species = Some(vs);
            }
            Words::Own(own) => {
                let vs = text.own(own, deadline)?;
                // A few lists at most are in use; drop the rest.
                if self.own.len() >= 8 {
                    self.own.clear();
                }
                self.own.insert(own.to_vec(), vs);
            }
        }
        Ok(())
    }

    /// The words of a ready list that match the picture's unit vector `v`.
    fn matches(
        &self,
        words: &Words<'_>,
        v: &[f32],
        scoring: &Scoring,
    ) -> Result<Vec<KeywordScore>, BackendError> {
        let not_ready = || BackendError::Lost("its word list is not ready".into());
        Ok(match words {
            Words::Keywords => {
                let vocab = self.keywords.as_ref().ok_or_else(not_ready)?;
                results::matches(v, vocab, VOCABULARY, scoring)
            }
            Words::Species => {
                let vocab = self.species.as_ref().ok_or_else(not_ready)?;
                results::matches(v, vocab, zeroshot::labels(), scoring)
            }
            Words::Own(own) => {
                let vocab = self.own.get(*own).ok_or_else(not_ready)?;
                let labels: Vec<&str> = own.iter().map(String::as_str).collect();
                results::matches(v, vocab, &labels, scoring)
            }
        })
    }
}

struct Clip {
    vision: Session,
    text: Arc<ClipText>,
    pre: Preprocess,
    dir: PathBuf,
    dim: usize,
    lists: Lists,
}

impl Clip {
    fn load(
        model: &'static ModelChoice,
        dir: &Path,
        threads: usize,
        deadline: &Deadline,
    ) -> Result<Self, BackendError> {
        let vision = session(dir, "onnx/vision_model_quantized.onnx", threads)?;
        let text = Arc::new(ClipText::open_builtin(dir, threads)?);
        let pre = Preprocess::read(dir, Family::Clip)?;
        let dim = model.dim.unwrap_or(0) as usize;
        // The keyword list is embedded at load, as before: 564 prompts, a
        // few seconds, not cached.
        let prompts = keyword_prompts();
        let mut vocab = Vec::with_capacity(prompts.len());
        for batch in prompts.chunks(zeroshot::BATCH) {
            deadline
                .check()
                .map_err(|_| load_err("loading took too long"))?;
            let batch: Vec<&str> = batch.iter().map(String::as_str).collect();
            vocab.extend(text.embed_batch(&batch, deadline).map_err(load_err)?);
        }
        if vocab.iter().any(|v| v.len() != dim) {
            return Err(load_err(format!("its vectors are not {dim} long")));
        }
        Ok(Self {
            vision,
            text,
            pre,
            dir: dir.to_owned(),
            dim,
            lists: Lists {
                keywords: Some(vocab),
                ..Lists::default()
            },
        })
    }

    fn prepare(&mut self, words: &Words<'_>, deadline: &Deadline) -> Result<(), BackendError> {
        self.lists.prepare(
            &self.text,
            &self.dir,
            self.dim,
            SpeciesPrompt::Plain,
            words,
            deadline,
        )
    }

    fn match_words(
        &mut self,
        list: &Words<'_>,
        scoring: &Scoring,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Keyworded, BackendError> {
        if let Words::Own(_) = list {
            // Own words are quick; embedded here if no prepare ran.
            self.prepare(list, deadline)?;
        }
        let v = self.picture(image, deadline)?;
        Ok(Keyworded {
            keywords: self.lists.matches(list, &v, scoring)?,
            vector: v,
        })
    }

    /// The second look at what a detector found ([`second_look`]).
    fn look_again(
        &mut self,
        found: Vec<Found>,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Vec<Found>, BackendError> {
        let words = Words::Own(second_look::prompts());
        self.prepare(&words, deadline)?;
        let mut out = Vec::with_capacity(found.len());
        let mut looked = 0;
        for mut f in found {
            let piece = (looked < second_look::MAX_BOXES && second_look::looks_at(&f))
                .then(|| second_look::piece(image.rgb, f.at))
                .flatten();
            let Some(rgb) = piece else {
                out.push(f);
                continue;
            };
            looked += 1;
            let part = TagImage {
                rgb: &rgb,
                name: image.name,
            };
            let v = self.picture(&part, deadline)?;
            let names = self.lists.own.get(second_look::prompts());
            let cosines: Vec<f32> = names
                .into_iter()
                .flatten()
                .map(|n| n.iter().zip(&v).map(|(a, b)| a * b).sum())
                .collect();
            match second_look::judge(&f.label, f.score.unwrap_or(0.0), &cosines) {
                Verdict::Keep => {}
                Verdict::Rename(label, share) => {
                    f.label = label.to_owned();
                    f.score = Some(share);
                }
                Verdict::Drop => continue,
            }
            out.push(f);
        }
        Ok(out)
    }

    /// The picture's unit vector.
    fn picture(&mut self, image: &TagImage, deadline: &Deadline) -> Result<Vec<f32>, BackendError> {
        let (shape, data) = self.pre.tensor(image.rgb);
        let input = Tensor::from_array((shape, data)).map_err(lost)?;
        let dog = Watchdog::start(deadline)?;
        let out = self
            .vision
            .run_with_options(ort::inputs!["pixel_values" => input], &dog.options)
            .map_err(run_err(deadline))?;
        Ok(results::unit(extract(&out, "image_embeds")?.data))
    }
}

// ----------------------------------------------------------- Florence-2 --

struct Florence {
    vision: Session,
    embed: Session,
    encoder: Session,
    decoder: Session,
    tokenizer: Tokenizer,
    prompts: HashMap<String, String>,
    pre: Preprocess,
    layers: usize,
    heads: i64,
    head_dim: i64,
    no_repeat: usize,
    rng: u64,
}

const DECODER_START: u32 = 2;
const BOS: u32 = 0;
const EOS: u32 = 2;

/// How the next token is chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    Greedy,
    /// Temperature, then one of the `top_k` likeliest at random.
    Sampled {
        temperature: f32,
        top_k: usize,
    },
}

/// Regenerate's sampling (docs/07-tagging.md, "Description").
pub const SAMPLED: Pick = Pick::Sampled {
    temperature: 0.7,
    top_k: 50,
};

type Inputs<'a> = Vec<(
    std::borrow::Cow<'a, str>,
    ort::session::SessionInputValue<'a>,
)>;

impl Florence {
    fn load(dir: &Path, threads: usize) -> Result<Self, BackendError> {
        let pre = Preprocess::read(dir, Family::Florence2)?;
        let c = read_json(dir, "preprocessor_config.json")?;
        let prompts: HashMap<String, String> = c["task_prompts_without_inputs"]
            .as_object()
            .map(|o| {
                o.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        for task in ["<MORE_DETAILED_CAPTION>", "<OD>"] {
            if !prompts.contains_key(task) {
                return Err(load_err(format!(
                    "preprocessor_config.json has no prompt for {task}"
                )));
            }
        }
        let no_repeat = read_json(dir, "generation_config.json")
            .ok()
            .and_then(|g| g["no_repeat_ngram_size"].as_u64())
            .unwrap_or(0) as usize;
        let decoder = session(dir, "onnx/decoder_model_merged_quantized.onnx", threads)?;
        let layers = decoder
            .inputs()
            .iter()
            .filter(|i| i.name().ends_with(".decoder.key"))
            .count();
        let (heads, head_dim) = decoder
            .inputs()
            .iter()
            .find(|i| i.name().ends_with(".decoder.key"))
            .and_then(|i| match i.dtype() {
                ort::value::ValueType::Tensor { shape, .. } if shape.len() == 4 => {
                    Some((shape[1], shape[3]))
                }
                _ => None,
            })
            .ok_or_else(|| load_err("the decoder has no cache inputs"))?;
        Ok(Self {
            vision: session(dir, "onnx/vision_encoder_quantized.onnx", threads)?,
            embed: session(dir, "onnx/embed_tokens_quantized.onnx", threads)?,
            encoder: session(dir, "onnx/encoder_model_quantized.onnx", threads)?,
            decoder,
            tokenizer: tokenizer(dir)?,
            prompts,
            pre,
            layers,
            heads,
            head_dim,
            no_repeat,
            rng: seed(),
        })
    }

    fn features(
        &mut self,
        rgb: &RgbImage,
        dog: &Watchdog,
        deadline: &Deadline,
    ) -> Result<Owned, BackendError> {
        let (shape, data) = self.pre.tensor(rgb);
        let input = Tensor::from_array((shape, data)).map_err(lost)?;
        let out = self
            .vision
            .run_with_options(ort::inputs!["pixel_values" => input], &dog.options)
            .map_err(run_err(deadline))?;
        extract(&out, "image_features")
    }

    fn embed(
        &mut self,
        ids: &[i64],
        dog: &Watchdog,
        deadline: &Deadline,
    ) -> Result<Owned, BackendError> {
        let input = Tensor::from_array((vec![1, ids.len() as i64], ids.to_vec())).map_err(lost)?;
        let out = self
            .embed
            .run_with_options(ort::inputs!["input_ids" => input], &dog.options)
            .map_err(run_err(deadline))?;
        extract(&out, "inputs_embeds")
    }

    /// `florence_task`: the raw text of one task, special tokens kept.
    #[allow(clippy::too_many_arguments)]
    fn task(
        &mut self,
        features: &Owned,
        task: &str,
        max_new: usize,
        pick: Pick,
        dog: &Watchdog,
        deadline: &Deadline,
    ) -> Result<String, BackendError> {
        let prompt = self.prompts[task].clone();
        let enc = self.tokenizer.encode(prompt, true).map_err(lost)?;
        let ids: Vec<i64> = enc.get_ids().iter().map(|&i| i64::from(i)).collect();
        let prompt_embeds = self.embed(&ids, dog, deadline)?;
        let d = *features.shape.last().unwrap_or(&768);
        let n = features.shape[1] + prompt_embeds.shape[1];
        let mut joined = features.data.clone();
        joined.extend_from_slice(&prompt_embeds.data);
        let mask = vec![1i64; usize::try_from(n).unwrap_or(0)];
        let memory = {
            let embeds = Tensor::from_array((vec![1, n, d], joined)).map_err(lost)?;
            let mask = Tensor::from_array((vec![1, n], mask.clone())).map_err(lost)?;
            let out = self
                .encoder
                .run_with_options(
                    ort::inputs!["inputs_embeds" => embeds, "attention_mask" => mask],
                    &dog.options,
                )
                .map_err(run_err(deadline))?;
            extract(&out, "last_hidden_state")?
        };
        let empty = Owned {
            shape: vec![1, self.heads, 0, self.head_dim],
            data: Vec::new(),
        };
        let mut past_dec: Vec<(Owned, Owned)> = Vec::new();
        let mut past_enc: Vec<(Owned, Owned)> = Vec::new();
        let mut tokens: Vec<u32> = Vec::new();
        let mut last = DECODER_START;
        for step in 0..max_new {
            deadline.check()?;
            let embeds = self.embed(&[i64::from(last)], dog, deadline)?;
            let first = step == 0;
            let mut inputs: Inputs<'_> = vec![
                ("inputs_embeds".into(), embeds.tensor()?.into()),
                ("encoder_hidden_states".into(), memory.tensor()?.into()),
                (
                    "encoder_attention_mask".into(),
                    Tensor::from_array((vec![1, n], mask.clone()))
                        .map_err(lost)?
                        .into(),
                ),
                (
                    "use_cache_branch".into(),
                    Tensor::from_array((vec![1i64], vec![!first]))
                        .map_err(lost)?
                        .into(),
                ),
            ];
            for l in 0..self.layers {
                let (dk, dv) = past_dec.get(l).map_or((&empty, &empty), |(k, v)| (k, v));
                let (ek, ev) = past_enc.get(l).map_or((&empty, &empty), |(k, v)| (k, v));
                for (name, t) in [
                    (format!("past_key_values.{l}.decoder.key"), dk),
                    (format!("past_key_values.{l}.decoder.value"), dv),
                    (format!("past_key_values.{l}.encoder.key"), ek),
                    (format!("past_key_values.{l}.encoder.value"), ev),
                ] {
                    inputs.push((name.into(), t.tensor()?.into()));
                }
            }
            let out = self
                .decoder
                .run_with_options(inputs, &dog.options)
                .map_err(run_err(deadline))?;
            let logits = extract(&out, "logits")?;
            let mut dec = Vec::with_capacity(self.layers);
            for l in 0..self.layers {
                dec.push((
                    extract(&out, &format!("present.{l}.decoder.key"))?,
                    extract(&out, &format!("present.{l}.decoder.value"))?,
                ));
                if first {
                    past_enc.push((
                        extract(&out, &format!("present.{l}.encoder.key"))?,
                        extract(&out, &format!("present.{l}.encoder.value"))?,
                    ));
                }
            }
            drop(out);
            past_dec = dec;
            let vocab = (*logits.shape.last().unwrap_or(&1)).max(1) as usize;
            let row = &logits.data[logits.data.len() - vocab..];
            let next = if first {
                BOS
            } else {
                let banned = banned_tokens(&tokens, self.no_repeat);
                choose(row, &banned, pick, &mut self.rng)
            };
            tokens.push(next);
            if next == EOS {
                break;
            }
            last = next;
        }
        self.tokenizer.decode(&tokens, false).map_err(lost)
    }
}

/// Tokens that would repeat an n-gram already written
/// (`no_repeat_ngram_size` of the model's generation settings).
fn banned_tokens(tokens: &[u32], n: usize) -> Vec<u32> {
    if n == 0 || tokens.len() + 1 < n {
        return Vec::new();
    }
    let prefix = &tokens[tokens.len() + 1 - n..];
    tokens
        .windows(n)
        .filter(|w| &w[..n - 1] == prefix)
        .map(|w| w[n - 1])
        .collect()
}

fn seed() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    t | 1
}

fn next_random(state: &mut u64) -> f64 {
    // xorshift64*
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
}

/// The next token from one row of logits.
fn choose(row: &[f32], banned: &[u32], pick: Pick, rng: &mut u64) -> u32 {
    let allowed = |i: usize| !banned.contains(&(i as u32));
    match pick {
        Pick::Greedy => row
            .iter()
            .enumerate()
            .filter(|(i, _)| allowed(*i))
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map_or(EOS, |(i, _)| i as u32),
        Pick::Sampled { temperature, top_k } => {
            let mut top: Vec<(usize, f32)> = row
                .iter()
                .enumerate()
                .filter(|(i, _)| allowed(*i))
                .map(|(i, l)| (i, l / temperature))
                .collect();
            top.sort_by(|a, b| b.1.total_cmp(&a.1));
            top.truncate(top_k.max(1));
            let max = top.first().map_or(0.0, |t| t.1);
            let weights: Vec<f64> = top.iter().map(|(_, l)| f64::from(l - max).exp()).collect();
            let sum: f64 = weights.iter().sum();
            let mut r = next_random(rng) * sum;
            for ((i, _), w) in top.iter().zip(&weights) {
                if r < *w {
                    return *i as u32;
                }
                r -= w;
            }
            top.last().map_or(EOS, |t| t.0 as u32)
        }
    }
}

// ---------------------------------------------------------- classifier --

/// A custom image classifier (docs/07-tagging.md, "Custom models"): one
/// session, one picture in, one score for each label out.
struct Detector {
    session: Session,
    input: String,
    spec: detect::Spec,
}

impl Detector {
    fn load(model: &ModelChoice, dir: &Path, threads: usize) -> Result<Self, BackendError> {
        let file =
            super::custom::onnx_file(model).ok_or_else(|| load_err("it has no ONNX file"))?;
        let config = read_json(dir, super::hf::CONFIG)?;
        let pre = read_json(dir, super::hf::PREPROCESSOR)?;
        let spec = detect::parse(&config, &pre).map_err(load_err)?;
        let session = session(dir, file, threads)?;
        let shape = |o: &ort::value::Outlet| -> Vec<i64> {
            o.dtype()
                .tensor_shape()
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default()
        };
        let input = session
            .inputs()
            .first()
            .ok_or_else(|| load_err("it has no image input"))?;
        let output = |name: &str| session.outputs().iter().find(|o| o.name() == name);
        let (Some(logits), Some(boxes)) = (output("logits"), output("pred_boxes")) else {
            return Err(load_err("the detector must return logits and pred_boxes"));
        };
        if session.inputs().len() != 1
            || [input, logits, boxes]
                .iter()
                .any(|o| o.dtype().tensor_type() != Some(ort::value::TensorElementType::Float32))
        {
            return Err(load_err(
                "the detector must take one float RGB image and return float scores and boxes",
            ));
        }
        detect::check_shapes(&spec, &shape(input), &shape(logits), &shape(boxes))
            .map_err(load_err)?;
        let input = input.name().to_owned();
        Ok(Self {
            session,
            input,
            spec,
        })
    }

    fn detect(
        &mut self,
        scoring: &Scoring,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Described, BackendError> {
        deadline.check()?;
        if image.rgb.width() == 0 || image.rgb.height() == 0 {
            return Err(BackendError::Photo("the picture has no pixels".into()));
        }
        let (shape, data) = detect::tensor(&self.spec, image.rgb);
        let input = Tensor::from_array((shape, data)).map_err(lost)?;
        let dog = Watchdog::start(deadline)?;
        let out = self
            .session
            .run_with_options(ort::inputs![self.input.as_str() => input], &dog.options)
            .map_err(run_err(deadline))?;
        let (_, logits) = out["logits"].try_extract_tensor::<f32>().map_err(lost)?;
        let (_, boxes) = out["pred_boxes"]
            .try_extract_tensor::<f32>()
            .map_err(lost)?;
        detect::objects(&self.spec, logits, boxes, scoring).map_err(BackendError::Photo)
    }
}

/// The face detector (issue 338).
struct Yunet {
    session: Session,
    input: String,
    /// SFace, which compares the faces found.
    compare: Session,
    compare_input: String,
}

impl Yunet {
    /// Its outputs for a stride: class score, object score, box and points.
    fn outputs(stride: u32) -> [String; 4] {
        ["cls", "obj", "bbox", "kps"].map(|name| format!("{name}_{stride}"))
    }

    fn load(model: &ModelChoice, dir: &Path, threads: usize) -> Result<Self, BackendError> {
        let file = model
            .files
            .first()
            .ok_or_else(|| load_err("it has no ONNX file"))?;
        let session = session(dir, file.path, threads)?;
        let fits = yunet::STRIDES
            .iter()
            .flat_map(|s| Self::outputs(*s))
            .all(|name| session.outputs().iter().any(|o| o.name() == name));
        let (Some(input), true) = (session.inputs().first(), fits) else {
            return Err(load_err("it is not the face detector Owlbum knows"));
        };
        let input = input.name().to_owned();
        let compare = self::session(dir, super::catalogue::SFACE_FILE, threads)?;
        let Some(compare_input) = compare.inputs().first().map(|i| i.name().to_owned()) else {
            return Err(load_err("it is not the face model Owlbum knows"));
        };
        Ok(Self {
            session,
            input,
            compare,
            compare_input,
        })
    }

    fn detect(
        &mut self,
        scoring: &Scoring,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Described, BackendError> {
        let size = image.rgb.dimensions();
        if size.0 == 0 || size.1 == 0 {
            return Err(BackendError::Photo("the picture has no pixels".into()));
        }
        let dog = Watchdog::start(deadline)?;
        let mut faces = Vec::new();
        for look in yunet::looks(size.0, size.1) {
            deadline.check()?;
            let input = Tensor::from_array(yunet::tensor(image.rgb, &look)).map_err(lost)?;
            let out = self
                .session
                .run_with_options(ort::inputs![self.input.as_str() => input], &dog.options)
                .map_err(run_err(deadline))?;
            for stride in yunet::STRIDES {
                let names = Self::outputs(stride);
                let read = |name: &String| {
                    out[name.as_str()]
                        .try_extract_tensor::<f32>()
                        .map(|(_, v)| v)
                        .map_err(lost)
                };
                let cells = yunet::Cells {
                    stride,
                    class: read(&names[0])?,
                    object: read(&names[1])?,
                    boxes: read(&names[2])?,
                    marks: read(&names[3])?,
                };
                faces.extend(
                    yunet::decode(&cells, &look, size, scoring.threshold)
                        .map_err(BackendError::Photo)?,
                );
            }
        }
        let mut failed = None;
        let found = yunet::result(faces, size, scoring, |face| {
            if failed.is_some() {
                return None;
            }
            let input = sface::tensor(image.rgb, &face.marks)?;
            let run = || {
                deadline.check()?;
                let input = Tensor::from_array(input).map_err(lost)?;
                let out = self
                    .compare
                    .run_with_options(
                        ort::inputs![self.compare_input.as_str() => input],
                        &dog.options,
                    )
                    .map_err(run_err(deadline))?;
                let (_, raw) = out[0].try_extract_tensor::<f32>().map_err(lost)?;
                Ok(sface::vector(raw))
            };
            run().unwrap_or_else(|e| {
                failed = Some(e);
                None
            })
        });
        failed.map_or(Ok(found), Err)
    }
}

struct Classifier {
    session: Session,
    input: String,
    spec: Spec,
}

impl Classifier {
    fn load(model: &ModelChoice, dir: &Path, threads: usize) -> Result<Self, BackendError> {
        let onnx =
            super::custom::onnx_file(model).ok_or_else(|| load_err("it has no ONNX file"))?;
        let config = read_json(dir, super::hf::CONFIG)?;
        let pre = if dir.join(super::hf::PREPROCESSOR).is_file() {
            Some(read_json(dir, super::hf::PREPROCESSOR)?)
        } else {
            None
        };
        let mut spec = classify::parse(&config, pre.as_ref()).map_err(load_err)?;
        let session = session(dir, onnx, threads)?;
        let shape = |o: &ort::value::Outlet| -> Vec<i64> {
            o.dtype()
                .tensor_shape()
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default()
        };
        let (Some(i), Some(o)) = (session.inputs().first(), session.outputs().first()) else {
            return Err(load_err("it has no input or no output"));
        };
        if session.inputs().len() != 1
            || i.dtype().tensor_type() != Some(ort::value::TensorElementType::Float32)
        {
            return Err(load_err("it does not take one picture of float numbers"));
        }
        classify::check_shapes(&mut spec, &shape(i), &shape(o)).map_err(load_err)?;
        let input = i.name().to_owned();
        Ok(Self {
            session,
            input,
            spec,
        })
    }

    fn classify(
        &mut self,
        scoring: &Scoring,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Classified, BackendError> {
        let mut best = self.scores(image.rgb, deadline)?;
        let mut decided = None;
        if scoring.closer {
            // Look closer (issue 310): the part of the photo the model is
            // surest about, with the whole photo.
            let (w, h) = image.rgb.dimensions();
            let (iw, ih) = self.spec.input_size();
            let mut surest: Option<(Vec<f32>, Rect)> = None;
            for (x, y, side) in classify::parts(w, h, iw.min(ih)) {
                let part = image::imageops::crop_imm(image.rgb, x, y, side, side).to_image();
                let scores = self.scores(&part, deadline)?;
                if surest
                    .as_ref()
                    .is_none_or(|(s, _)| classify::top(&scores) > classify::top(s))
                {
                    let at = Rect {
                        x: f64::from(x) / f64::from(w),
                        y: f64::from(y) / f64::from(h),
                        w: f64::from(side) / f64::from(w),
                        h: f64::from(side) / f64::from(h),
                    };
                    surest = Some((scores, at));
                }
            }
            if let Some((s, at)) = surest {
                decided = Some((best.clone(), at));
                classify::keep_best(&mut best, &s);
            }
        }
        let keywords = classify::best_of(&self.spec, &best, scoring.threshold, scoring.max);
        let parts = decided.map_or_else(Vec::new, |(whole, at)| {
            classify::part_boxes(&self.spec, &whole, &keywords, at)
        });
        Ok(Classified { keywords, parts })
    }

    /// One picture's score for each label.
    fn scores(
        &mut self,
        rgb: &image::RgbImage,
        deadline: &Deadline,
    ) -> Result<Vec<f32>, BackendError> {
        let (shape, data) = classify::tensor(&self.spec, rgb);
        let input = Tensor::from_array((shape, data)).map_err(lost)?;
        let dog = Watchdog::start(deadline)?;
        let out = self
            .session
            .run_with_options(ort::inputs![self.input.as_str() => input], &dog.options)
            .map_err(run_err(deadline))?;
        let (_, logits) = out[0].try_extract_tensor::<f32>().map_err(lost)?;
        Ok(classify::scores(&self.spec, logits))
    }
}

// ------------------------------------------------------ CLIP species --

/// The dimensions of a session input or output, `-1` when free.
fn dims(o: &ort::value::Outlet) -> Vec<i64> {
    o.dtype()
        .tensor_shape()
        .map(|s| s.iter().copied().collect())
        .unwrap_or_default()
}

fn element(o: &ort::value::Outlet) -> Option<ort::value::TensorElementType> {
    o.dtype().tensor_type()
}

/// A custom CLIP model's text encoder, opened at its first use (a list to
/// embed, or a search) and kept while the model is loaded. A model whose
/// lists are all cached never opens it, which saves its memory.
struct LazyText {
    dir: PathBuf,
    file: &'static str,
    threads: usize,
    text: Mutex<Option<Arc<ClipText>>>,
}

impl LazyText {
    fn get(&self) -> Result<Arc<ClipText>, BackendError> {
        let mut text = self.text.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(t) = text.as_ref() {
            return Ok(Arc::clone(t));
        }
        let t = Arc::new(ClipText::open_custom(&self.dir, self.file, self.threads)?);
        *text = Some(Arc::clone(&t));
        Ok(t)
    }
}

impl TextEmbedder for LazyText {
    fn embed(&self, text: &str, deadline: &Deadline) -> Result<Vec<f32>, BackendError> {
        self.get()?.embed(text, deadline)
    }
}

/// A CLIP-family species model such as BioCLIP (docs/07-tagging.md,
/// "Custom models", layout (b)): its image encoder, and the lists its text
/// encoder embeds (the species list by default; issue 290 added the
/// keyword list and own words), each made once and cached.
struct ClipSpecies {
    vision: Session,
    input: String,
    spec: Spec,
    dir: PathBuf,
    dim: usize,
    text: Arc<LazyText>,
    lists: Lists,
}

impl ClipSpecies {
    fn load(dir: &Path, model: &'static ModelChoice, threads: usize) -> Result<Self, BackendError> {
        use ort::value::TensorElementType::Float32;
        let (Some(image_file), Some(text_file)) = (
            super::custom::onnx_file(model),
            super::custom::text_onnx_file(model),
        ) else {
            return Err(load_err("it has no image and text encoder"));
        };
        let vision = session(dir, image_file, threads)?;
        let (Some(vi), Some(vo)) = (vision.inputs().first(), vision.outputs().first()) else {
            return Err(load_err("its image encoder has no input or no output"));
        };
        if vision.inputs().len() != 1
            || element(vi) != Some(Float32)
            || element(vo) != Some(Float32)
        {
            return Err(load_err(
                "its image encoder does not take and give float32 numbers",
            ));
        }
        let shape = dims(vi);
        if shape.len() != 4 || !(shape[1] == 3 || shape[1] < 0) {
            return Err(load_err(format!(
                "its image input is {shape:?}, not a picture [batch, 3, height, width]"
            )));
        }
        let mut spec = zeroshot::picture_spec(u32::try_from(shape[2]).unwrap_or(224));
        if let (Ok(h), Ok(w)) = (u32::try_from(shape[2]), u32::try_from(shape[3])) {
            spec.fit_to(w, h);
        }
        let input = vi.name().to_owned();
        let dim = usize::try_from(dims(vo).last().copied().unwrap_or(-1))
            .ok()
            .filter(|d| *d > 0)
            .ok_or_else(|| load_err("its image encoder's output size is not fixed"))?;
        Ok(Self {
            vision,
            input,
            spec,
            dir: dir.to_owned(),
            dim,
            text: Arc::new(LazyText {
                dir: dir.to_owned(),
                file: text_file,
                threads,
                text: Mutex::new(None),
            }),
            lists: Lists::default(),
        })
    }

    fn prepare(&mut self, words: &Words<'_>, deadline: &Deadline) -> Result<(), BackendError> {
        if self.lists.ready(words) {
            return Ok(());
        }
        // The species list's cache is read without opening the text
        // encoder.
        if *words == Words::Species {
            let n = zeroshot::list().len();
            if let Some(vs) =
                zeroshot::read_cache(&self.dir, &zeroshot::species_stem(), n, self.dim)
            {
                self.lists.species = Some(vs);
                return Ok(());
            }
        }
        let text = self.text.get()?;
        self.lists.prepare(
            &text,
            &self.dir,
            self.dim,
            SpeciesPrompt::Taxonomic,
            words,
            deadline,
        )
    }

    /// The picture's unit vector.
    fn picture(&mut self, image: &TagImage, deadline: &Deadline) -> Result<Vec<f32>, BackendError> {
        let (shape, data) = classify::tensor(&self.spec, image.rgb);
        let input = Tensor::from_array((shape, data)).map_err(lost)?;
        let dog = Watchdog::start(deadline)?;
        let out = self
            .vision
            .run_with_options(ort::inputs![self.input.as_str() => input], &dog.options)
            .map_err(run_err(deadline))?;
        let (_, v) = out[0].try_extract_tensor::<f32>().map_err(lost)?;
        Ok(results::unit(v.to_vec()))
    }

    fn match_words(
        &mut self,
        list: &Words<'_>,
        scoring: &Scoring,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Keyworded, BackendError> {
        let v = self.picture(image, deadline)?;
        Ok(Keyworded {
            keywords: self.lists.matches(list, &v, scoring)?,
            vector: v,
        })
    }
}

/// A loaded model, by its method's runner.
enum Runner {
    /// Boxed: by far the largest.
    Florence(Box<Florence>),
    Clip(Clip),
    Classifier(Classifier),
    Detector(Detector),
    Yunet(Yunet),
    ClipSpecies(ClipSpecies),
}

// --------------------------------------------------------------- backend --

/// Runs the real models. Each model is loaded once, whatever number of
/// taggers use it.
pub struct OnnxBackend {
    runners: Vec<(&'static ModelChoice, Runner)>,
}

fn not_loaded(model: &str) -> BackendError {
    BackendError::Lost(format!("{model} is not loaded"))
}

impl OnnxBackend {
    /// Starts ONNX Runtime; the reason when it cannot.
    pub fn new() -> Result<Self, String> {
        environment()?;
        Ok(Self {
            runners: Vec::new(),
        })
    }

    fn runner(&mut self, model: &str) -> Result<&mut Runner, BackendError> {
        self.runners
            .iter_mut()
            .find(|(m, _)| m.id == model)
            .map(|(_, r)| r)
            .ok_or_else(|| not_loaded(model))
    }

    fn florence(&mut self, model: &str) -> Result<&mut Florence, BackendError> {
        match self.runner(model)? {
            Runner::Florence(f) => Ok(f),
            _ => Err(BackendError::Lost(format!("{model} does not describe"))),
        }
    }

    /// A caption with any picking, for the prototype and the real-model
    /// tests.
    pub fn caption_with(
        &mut self,
        model: &str,
        image: &TagImage,
        pick: Pick,
        deadline: &Deadline,
    ) -> Result<String, BackendError> {
        let f = self.florence(model)?;
        let dog = Watchdog::start(deadline)?;
        let features = f.features(image.rgb, &dog, deadline)?;
        let raw = f.task(
            &features,
            "<MORE_DETAILED_CAPTION>",
            100,
            pick,
            &dog,
            deadline,
        )?;
        Ok(results::clean_caption(&raw).unwrap_or_default())
    }
}

impl TagBackend for OnnxBackend {
    fn load(
        &mut self,
        model: &'static ModelChoice,
        dir: &Path,
        threads: usize,
        deadline: &Deadline,
    ) -> Result<(), BackendError> {
        self.unload(model.id);
        let runner = match model.family {
            Family::Florence2 => Runner::Florence(Box::new(Florence::load(dir, threads)?)),
            Family::Clip => Runner::Clip(Clip::load(model, dir, threads, deadline)?),
            Family::Classifier => Runner::Classifier(Classifier::load(model, dir, threads)?),
            Family::Detector => Runner::Detector(Detector::load(model, dir, threads)?),
            Family::Yunet => Runner::Yunet(Yunet::load(model, dir, threads)?),
            Family::ClipSpecies => Runner::ClipSpecies(ClipSpecies::load(dir, model, threads)?),
            Family::Fake => return Err(load_err("a fake model cannot run here")),
            Family::Program => return Err(load_err("a local program has no model")),
        };
        self.runners.push((model, runner));
        Ok(())
    }

    fn unload(&mut self, model: &str) {
        self.runners.retain(|(m, _)| m.id != model);
    }

    fn loaded(&self) -> Vec<&'static str> {
        self.runners.iter().map(|(m, _)| m.id).collect()
    }

    fn describe(
        &mut self,
        model: &str,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Described, BackendError> {
        let f = self.florence(model)?;
        let dog = Watchdog::start(deadline)?;
        let features = f.features(image.rgb, &dog, deadline)?;
        let caption = f.task(
            &features,
            "<MORE_DETAILED_CAPTION>",
            100,
            Pick::Greedy,
            &dog,
            deadline,
        )?;
        let od = f.task(&features, "<OD>", 256, Pick::Greedy, &dog, deadline)?;
        Ok(Described {
            description: results::clean_caption(&caption),
            objects: results::count_objects(&od),
            found: results::found_objects(&od),
        })
    }

    fn caption(
        &mut self,
        model: &str,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<String, BackendError> {
        self.caption_with(model, image, SAMPLED, deadline)
    }

    fn match_words(
        &mut self,
        model: &str,
        words: &Words<'_>,
        scoring: &Scoring,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Keyworded, BackendError> {
        match self.runner(model)? {
            Runner::Clip(c) => c.match_words(words, scoring, image, deadline),
            Runner::ClipSpecies(c) => c.match_words(words, scoring, image, deadline),
            _ => Err(BackendError::Photo(format!(
                "{model} cannot match that word list"
            ))),
        }
    }

    fn prepare(
        &mut self,
        model: &str,
        words: &Words<'_>,
        deadline: &Deadline,
    ) -> Result<(), BackendError> {
        match self.runner(model)? {
            Runner::Clip(c) => c.prepare(words, deadline),
            Runner::ClipSpecies(c) => c.prepare(words, deadline),
            _ => Ok(()),
        }
    }

    fn prepared(&self, model: &str, words: &Words<'_>) -> bool {
        self.runners
            .iter()
            .find(|(m, _)| m.id == model)
            .is_none_or(|(_, r)| match r {
                Runner::Clip(c) => c.lists.ready(words),
                Runner::ClipSpecies(c) => c.lists.ready(words),
                _ => true,
            })
    }

    fn classify(
        &mut self,
        model: &str,
        scoring: &Scoring,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Classified, BackendError> {
        match self.runner(model)? {
            Runner::Classifier(c) => c.classify(scoring, image, deadline),
            _ => Err(BackendError::Lost(format!("{model} is not a classifier"))),
        }
    }

    fn detect(
        &mut self,
        model: &str,
        looker: Option<&str>,
        scoring: &Scoring,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Described, BackendError> {
        match self.runner(model)? {
            Runner::Yunet(y) => y.detect(scoring, image, deadline),
            Runner::Detector(d) => {
                let mut found = d.detect(scoring, image, deadline)?.found;
                if let Some(looker) = looker {
                    let Runner::Clip(clip) = self.runner(looker)? else {
                        return Err(BackendError::Lost(format!("{looker} is not a CLIP model")));
                    };
                    found = clip.look_again(found, image, deadline)?;
                }
                Ok(second_look::finish(found))
            }
            _ => Err(BackendError::Lost(format!(
                "{model} is not an object detector"
            ))),
        }
    }

    fn text_embedder(&self, model: &str) -> Option<Arc<dyn TextEmbedder>> {
        self.runners.iter().find_map(|(m, r)| match r {
            Runner::Clip(c) if m.id == model => Some(Arc::clone(&c.text) as Arc<dyn TextEmbedder>),
            Runner::ClipSpecies(c) if m.id == model => {
                Some(Arc::clone(&c.text) as Arc<dyn TextEmbedder>)
            }
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tagging::catalogue::Method;

    #[test]
    fn the_version_is_read_from_the_build_info() {
        let info =
            "ORT Build Info: git-branch=rel-1.31.1, git-commit-id=26250ae, build type=Release";
        assert_eq!(version_of(info), "1.31.1");
        assert_eq!(version_of(" custom build "), "custom build");
    }

    #[test]
    fn repeated_ngrams_are_banned() {
        // "a b c a b" with n = 3: the next "c" would repeat "a b c".
        assert_eq!(banned_tokens(&[1, 2, 3, 1, 2], 3), vec![3]);
        assert!(banned_tokens(&[1, 2], 3).is_empty());
        assert!(banned_tokens(&[1, 2, 3], 0).is_empty());
    }

    #[test]
    fn greedy_takes_the_likeliest_allowed_token() {
        let mut rng = 1;
        assert_eq!(choose(&[0.1, 3.0, 2.0], &[], Pick::Greedy, &mut rng), 1);
        assert_eq!(choose(&[0.1, 3.0, 2.0], &[1], Pick::Greedy, &mut rng), 2);
    }

    #[test]
    fn the_library_is_found_in_a_folder_only_when_it_is_there() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(library_in(dir.path()), None);
        std::fs::create_dir(dir.path().join(LIBRARY_FILE)).unwrap();
        assert_eq!(library_in(dir.path()), None, "a folder is not the library");
        std::fs::remove_dir(dir.path().join(LIBRARY_FILE)).unwrap();
        std::fs::write(dir.path().join(LIBRARY_FILE), b"x").unwrap();
        assert_eq!(library_in(dir.path()), Some(dir.path().join(LIBRARY_FILE)));
    }

    #[test]
    fn sampling_stays_in_the_top_k_and_varies() {
        let mut rng = 7;
        let row: Vec<f32> = (0..100).map(|i| i as f32 / 10.0).collect();
        let pick = Pick::Sampled {
            temperature: 0.7,
            top_k: 5,
        };
        let seen: std::collections::HashSet<u32> = (0..200)
            .map(|_| choose(&row, &[], pick, &mut rng))
            .collect();
        assert!(seen.iter().all(|t| *t >= 95));
        assert!(seen.len() > 1);
    }

    /// A custom classifier by hand (docs/07-tagging.md, "Custom models"):
    /// runs only when `OWLBUM_TEST_CLASSIFIER` names a folder holding a
    /// classifier's `config.json`, `preprocessor_config.json` and
    /// `onnx/model.onnx` (or the file `OWLBUM_TEST_CLASSIFIER_ONNX` names),
    /// and `OWLBUM_TEST_CLASSIFIER_PHOTO` a picture, shrunk as the medium
    /// thumbnail is; it prints the species and checks
    /// `OWLBUM_TEST_CLASSIFIER_EXPECT`, when given, is among them.
    /// `OWLBUM_TEST_CLASSIFIER_CLOSER=1` turns on Look closer (issue 310).
    /// Never downloads.
    #[test]
    fn a_custom_classifier_when_one_is_given() {
        let (Some(dir), Some(photo)) = (
            std::env::var_os("OWLBUM_TEST_CLASSIFIER").map(PathBuf::from),
            std::env::var_os("OWLBUM_TEST_CLASSIFIER_PHOTO").map(PathBuf::from),
        ) else {
            return;
        };
        let file = |path: &str| super::super::hf::EntryFile {
            path: path.to_owned(),
            bytes: 1,
            sha256: "0".repeat(64),
        };
        let onnx = std::env::var("OWLBUM_TEST_CLASSIFIER_ONNX")
            .unwrap_or_else(|_| "onnx/model.onnx".to_owned());
        let entry = super::super::hf::Entry {
            id: "hf-test-classifier-00000000".into(),
            repo: "test/classifier".into(),
            revision: "0".repeat(40),
            licence: "mit".into(),
            onnx: onnx.clone(),
            files: vec![file("config.json"), file(&onnx)],
            labels: 0,
            threshold: 0.05,
            kind: super::super::hf::Kind::Classifier,
            text_onnx: None,
            min_cosine: None,
            source: super::super::hf::Source::Hub,
        };
        let m: &'static ModelChoice = Box::leak(Box::new(super::super::custom::choice(
            &entry,
            Family::Classifier,
        )));
        let mut b = OnnxBackend::new().expect("ONNX Runtime starts");
        let long = Deadline::after(Duration::from_secs(120));
        b.load(m, &dir, default_threads(), &long).expect("loads");
        let full = image::open(&photo).expect("the photo reads");
        let side = crate::thumbs::make::MEDIUM_SIDE;
        let rgb = full
            .resize(side, side, image::imageops::FilterType::Triangle)
            .to_rgb8();
        let img = TagImage {
            rgb: &rgb,
            name: "photo.jpg",
        };
        let scoring = Scoring {
            threshold: classify::SPECIES_THRESHOLD,
            floor: None,
            max: classify::MAX_SPECIES,
            closer: std::env::var("OWLBUM_TEST_CLASSIFIER_CLOSER").is_ok_and(|v| v == "1"),
        };
        let long = Deadline::after(Duration::from_secs(1200));
        let t = std::time::Instant::now();
        let species = b.classify(m.id, &scoring, &img, &long).expect("runs");
        println!("species in {:?}: {species:?}", t.elapsed());
        if let Ok(expect) = std::env::var("OWLBUM_TEST_CLASSIFIER_EXPECT") {
            assert!(
                species.keywords.iter().any(|k| k.label == expect),
                "{species:?}"
            );
        }
    }

    /// Optional real-model contract check; never downloads or reads an album.
    /// Runs only when `OWLBUM_TEST_YUNET` names a folder holding the face
    /// detector's file and `OWLBUM_TEST_YUNET_PHOTOS` a `;`-separated list of
    /// pictures. `OWLBUM_TEST_YUNET_FACES`, when given, is how many faces
    /// each has, in the same order.
    #[test]
    fn the_face_detector_when_it_is_given() {
        let (Some(dir), Ok(photos)) = (
            std::env::var_os("OWLBUM_TEST_YUNET").map(PathBuf::from),
            std::env::var("OWLBUM_TEST_YUNET_PHOTOS"),
        ) else {
            return;
        };
        let model = super::super::catalogue::Catalogue::real()
            .get("yunet-sface")
            .unwrap();
        let scoring = Scoring {
            threshold: yunet::THRESHOLD,
            floor: None,
            max: yunet::MAX_FACES,
            closer: false,
        };
        let expected = std::env::var("OWLBUM_TEST_YUNET_FACES").unwrap_or_default();
        let mut expected = expected.split(';').filter_map(|n| n.parse::<usize>().ok());
        let mut detector = Yunet::load(model, &dir, 4).unwrap();
        for (name, rgb) in photos_from(&photos) {
            let t = std::time::Instant::now();
            let image = TagImage {
                rgb: &rgb,
                name: &name,
            };
            let r = detector
                .detect(&scoring, &image, &Deadline::after(Duration::from_secs(60)))
                .unwrap();
            println!("{name}: {} in {:?}", r.found.len(), t.elapsed());
            for f in &r.found {
                println!("  {:?} {:?}", f.score, f.at);
            }
            if let Some(n) = expected.next() {
                assert_eq!(r.found.len(), n, "{name}");
            }
        }
    }

    #[test]
    fn a_dfine_detector_when_one_is_given() {
        let Some(dir) = std::env::var_os("OWLBUM_TEST_DETECTOR").map(PathBuf::from) else {
            return;
        };
        let file = |path: &str| super::super::hf::EntryFile {
            path: path.into(),
            bytes: 1,
            sha256: "0".repeat(64),
        };
        let entry = super::super::hf::Entry {
            id: "hf-test-detector-00000000".into(),
            repo: "test/detector".into(),
            revision: "0".repeat(40),
            licence: "apache-2.0".into(),
            onnx: "model.onnx".into(),
            files: vec![
                file("config.json"),
                file("preprocessor_config.json"),
                file("model.onnx"),
            ],
            labels: 80,
            threshold: 0.5,
            kind: super::super::hf::Kind::Detector,
            text_onnx: None,
            min_cosine: None,
            source: super::super::hf::Source::Local,
        };
        let m = Box::leak(Box::new(super::super::custom::choice(
            &entry,
            Family::Classifier,
        )));
        let mut backend = OnnxBackend::new().expect("ONNX Runtime starts");
        let deadline = Deadline::after(Duration::from_secs(120));
        backend
            .load(m, &dir, 2, &deadline)
            .expect("the detector loads");
        let black = image::RgbImage::new(23, 17);
        let out = backend
            .detect(
                m.id,
                None,
                &Scoring {
                    threshold: 0.5,
                    floor: None,
                    max: 100,
                    closer: false,
                },
                &TagImage {
                    rgb: &black,
                    name: "generated black image",
                },
                &deadline,
            )
            .expect("the detector runs");
        assert!(out.description.is_none());
        assert!(out.objects.is_empty() && out.found.is_empty());
    }

    /// The detector and the CLIP model from two folders on given photos.
    #[test]
    fn the_second_look_when_models_are_given() {
        let var = |name: &str| std::env::var(name).ok();
        let (Some(detector), Some(clip), Some(photos)) = (
            var("OWLBUM_TEST_DETECTOR"),
            var("OWLBUM_TEST_CLIP"),
            var("OWLBUM_TEST_PHOTOS"),
        ) else {
            return;
        };
        let clip_model = super::super::catalogue::Catalogue::real()
            .get("clip-base-q8")
            .unwrap();
        let mut b = OnnxBackend::new().expect("ONNX Runtime starts");
        let deadline = Deadline::after(Duration::from_secs(600));
        b.runners.push((
            clip_model,
            Runner::Clip(Clip::load(clip_model, Path::new(&clip), 4, &deadline).unwrap()),
        ));
        let m = Box::leak(Box::new(ModelChoice {
            id: "detector",
            method: super::super::catalogue::Method::Detect,
            files: &[super::super::catalogue::ModelFile {
                path: "onnx/model.onnx",
                bytes: 1,
                sha256: "",
            }],
            ..*clip_model
        }));
        b.runners.push((
            m,
            Runner::Detector(Detector::load(m, Path::new(&detector), 4).unwrap()),
        ));
        let scoring = Scoring {
            threshold: 0.5,
            floor: None,
            max: 100,
            closer: false,
        };
        for (name, rgb) in photos_from(&photos) {
            let image = TagImage {
                rgb: &rgb,
                name: &name,
            };
            for looker in [None, Some(clip_model.id)] {
                let from = std::time::Instant::now();
                let out = b.detect(m.id, looker, &scoring, &image, &deadline).unwrap();
                println!("{name} {looker:?} {:?} {:?}", from.elapsed(), out.objects);
            }
        }
    }

    /// The opt-in photos: `;`-separated paths, decoded.
    fn photos_from(list: &str) -> Vec<(String, RgbImage)> {
        list.split(';')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let bytes = std::fs::read(p).expect("the photo reads");
                let rgb = image::load_from_memory(&bytes)
                    .expect("the photo decodes")
                    .to_rgb8();
                (p.to_owned(), rgb)
            })
            .collect()
    }

    /// The best `n` of a list for a picture vector: (label, softmax share
    /// with CLIP's logit scale, cosine), to choose thresholds by.
    fn best(v: &[f32], vocab: &[Vec<f32>], labels: &[&str], n: usize) -> Vec<(String, f32, f32)> {
        let shares = results::matches(
            v,
            vocab,
            labels,
            &Scoring {
                threshold: 0.0,
                floor: None,
                max: n,
                closer: false,
            },
        );
        shares
            .into_iter()
            .map(|k| {
                let i = labels.iter().position(|l| *l == k.label).unwrap();
                (k.label, k.score, results::dot(v, &vocab[i]))
            })
            .collect()
    }

    /// Texts a search by meaning might be given, for its threshold.
    const QUERIES: &[&str] = &[
        "a bird",
        "an insect",
        "a dog",
        "a workshop",
        "a mug",
        "a beach",
    ];

    fn any_label() -> Scoring {
        Scoring {
            threshold: 0.0,
            floor: None,
            max: 1,
            closer: false,
        }
    }

    /// A CLIP species model by hand (docs/07-tagging.md, "Custom models"):
    /// runs only when `OWLBUM_TEST_CLIP` names a folder holding
    /// `tokenizer.json`, `image_encoder_fp16.onnx` and
    /// `text_encoder_fp16.onnx` (the BioCLIP export), and
    /// `OWLBUM_TEST_CLIP_PHOTOS` a `;`-separated list of pictures. The first
    /// run embeds the whole species list into the folder's cache (long);
    /// with a cache there, the first 64 names are embedded again and must
    /// match it. Prints each photo's species, keywords and own words, and
    /// the cosines of a few search texts (issue 290). Never downloads.
    #[test]
    fn a_clip_species_model_when_one_is_given() {
        let (Some(dir), Some(photos)) = (
            std::env::var_os("OWLBUM_TEST_CLIP").map(PathBuf::from),
            std::env::var("OWLBUM_TEST_CLIP_PHOTOS").ok(),
        ) else {
            return;
        };
        let file = |path: &str| super::super::hf::EntryFile {
            path: path.to_owned(),
            bytes: 1,
            sha256: "0".repeat(64),
        };
        let entry = super::super::hf::Entry {
            id: "hf-test-clip-00000000".into(),
            repo: "test/clip".into(),
            revision: "0".repeat(40),
            licence: "mit".into(),
            onnx: "image_encoder_fp16.onnx".into(),
            files: vec![
                file("tokenizer.json"),
                file("image_encoder_fp16.onnx"),
                file("text_encoder_fp16.onnx"),
            ],
            labels: 0,
            threshold: zeroshot::SHARE_THRESHOLD,
            kind: super::super::hf::Kind::Clip,
            text_onnx: Some("text_encoder_fp16.onnx".into()),
            min_cosine: Some(zeroshot::COSINE_FLOOR),
            source: super::super::hf::Source::Hub,
        };
        let m: &'static ModelChoice = Box::leak(Box::new(super::super::custom::choice(
            &entry,
            Family::Classifier,
        )));
        let long = Deadline::after(Duration::from_secs(4 * 60 * 60));
        let cached = zeroshot::cache_path(&dir, &zeroshot::species_stem()).is_file();
        let mut b = OnnxBackend::new().expect("ONNX Runtime starts");
        let t = std::time::Instant::now();
        b.load(m, &dir, default_threads(), &long).expect("loads");
        println!("loaded in {:.1} s", t.elapsed().as_secs_f32());
        for words in [Words::Species, Words::Keywords] {
            let t = std::time::Instant::now();
            b.prepare(m.id, &words, &long)
                .expect("the list is made ready");
            println!("{words:?} ready in {:.1} s", t.elapsed().as_secs_f32());
        }
        if cached {
            let list = zeroshot::list();
            let prompts: Vec<&str> = list.iter().take(64).map(|s| s.prompt.as_str()).collect();
            let text = ClipText::open_custom(&dir, "text_encoder_fp16.onnx", default_threads())
                .expect("the text encoder opens");
            let again = text.embed_batch(&prompts, &long).expect("embeds");
            let Ok(Runner::ClipSpecies(c)) = b.runner(m.id) else {
                unreachable!()
            };
            let old = c.lists.species.as_ref().unwrap();
            for (a, b) in old.iter().zip(&again) {
                assert!(
                    results::dot(a, b) > 0.999,
                    "the text path matches the cache"
                );
            }
        }
        let own: Vec<String> = ["bird", "insect", "flower", "dog", "tool", "statue"]
            .iter()
            .map(|w| (*w).to_owned())
            .collect();
        b.prepare(m.id, &Words::Own(&own), &long).unwrap();
        let text = b.text_embedder(m.id).expect("a text side");
        let queries: Vec<Vec<f32>> = QUERIES
            .iter()
            .map(|q| text.embed(q, &long).unwrap())
            .collect();
        for (photo, rgb) in photos_from(&photos) {
            let img = TagImage {
                rgb: &rgb,
                name: "photo.jpg",
            };
            let t = std::time::Instant::now();
            let k = b
                .match_words(m.id, &Words::Species, &any_label(), &img, &long)
                .expect("runs");
            let took = t.elapsed();
            let Ok(Runner::ClipSpecies(c)) = b.runner(m.id) else {
                unreachable!()
            };
            let v = &k.vector;
            let own_labels: Vec<&str> = own.iter().map(String::as_str).collect();
            println!("{photo} ({took:?})");
            let species = c.lists.species.as_ref().unwrap();
            println!("  species {:?}", best(v, species, zeroshot::labels(), 3));
            let keywords = c.lists.keywords.as_ref().unwrap();
            println!("  keywords {:?}", best(v, keywords, VOCABULARY, 5));
            let own_vs = c.lists.own.get(&own).unwrap();
            println!("  own {:?}", best(v, own_vs, &own_labels, 3));
            let q: Vec<String> = QUERIES
                .iter()
                .zip(&queries)
                .map(|(t, q)| format!("{t} {:.3}", results::dot(v, q)))
                .collect();
            println!("  search {q:?}");
        }
    }

    /// The species list on a built-in CLIP model (issue 290), by hand:
    /// runs only when `OWLBUM_TEST_CLIP_SPECIES` names a downloaded
    /// built-in CLIP model's folder (its name is the model's id, such as
    /// `clip-base-q8`) and `OWLBUM_TEST_SPECIES_PHOTOS` a `;`-separated
    /// list of pictures. The first run embeds the whole list into the
    /// folder's cache and prints how long it took. Prints each photo's best
    /// species with their shares and cosines. Never downloads.
    #[test]
    fn the_species_list_on_a_builtin_clip_when_asked() {
        let (Some(dir), Some(photos)) = (
            std::env::var_os("OWLBUM_TEST_CLIP_SPECIES").map(PathBuf::from),
            std::env::var("OWLBUM_TEST_SPECIES_PHOTOS").ok(),
        ) else {
            return;
        };
        let id = dir.file_name().unwrap().to_string_lossy().into_owned();
        let m = super::super::catalogue::Catalogue::real()
            .get(&id)
            .expect("the folder is named after a built-in model");
        let long = Deadline::after(Duration::from_secs(4 * 60 * 60));
        let mut b = OnnxBackend::new().expect("ONNX Runtime starts");
        b.load(m, &dir, default_threads(), &long).expect("loads");
        let t = std::time::Instant::now();
        b.prepare(m.id, &Words::Species, &long)
            .expect("the list is made ready");
        println!(
            "{}: species list ready in {:.1} s",
            m.id,
            t.elapsed().as_secs_f32()
        );
        let text = b.text_embedder(m.id).expect("a text side");
        let queries: Vec<Vec<f32>> = QUERIES
            .iter()
            .map(|q| text.embed(q, &long).unwrap())
            .collect();
        for (photo, rgb) in photos_from(&photos) {
            let img = TagImage {
                rgb: &rgb,
                name: "photo.jpg",
            };
            let k = b
                .match_words(m.id, &Words::Species, &any_label(), &img, &long)
                .expect("runs");
            let Ok(Runner::Clip(c)) = b.runner(m.id) else {
                unreachable!()
            };
            println!("{photo}");
            let species = c.lists.species.as_ref().unwrap();
            println!(
                "  species {:?}",
                best(&k.vector, species, zeroshot::labels(), 3)
            );
            let q: Vec<String> = QUERIES
                .iter()
                .zip(&queries)
                .map(|(t, q)| format!("{t} {:.3}", results::dot(&k.vector, q)))
                .collect();
            println!("  search {q:?}");
        }
    }

    /// The real-model checks (docs/07-tagging.md, "Real-model tests"). They
    /// run only when `OWLBUM_TEST_MODELS_DIR` names a folder of downloaded
    /// models (`<folder>/<model id>/…`) and ONNX Runtime can be found
    /// (`OWLBUM_ORT_DYLIB`); otherwise they pass without doing anything.
    /// They never download.
    #[test]
    fn real_models_when_a_folder_is_given() {
        let Some(dir) = std::env::var_os("OWLBUM_TEST_MODELS_DIR").map(PathBuf::from) else {
            return;
        };
        let mut b = OnnxBackend::new().expect("ONNX Runtime starts");
        let cat = super::super::catalogue::Catalogue::real();
        let long = || Deadline::after(Duration::from_secs(600));
        let lake = owlbum_fixtures::picture::lake(640, 480);
        let img = TagImage {
            rgb: &lake,
            name: "lake.jpg",
        };
        for m in cat.all() {
            let mdir = dir.join(m.id);
            if !mdir.is_dir() {
                continue;
            }
            assert_eq!(
                super::super::install::verify(&mdir, m, true),
                super::super::install::InstallState::Ok,
                "{} passes its hashes",
                m.id
            );
            let t = std::time::Instant::now();
            b.load(m, &mdir, default_threads(), &long()).expect("loads");
            println!("{}: loaded in {:.1} s", m.id, t.elapsed().as_secs_f32());
            match m.method {
                Method::Describe => {
                    let t = std::time::Instant::now();
                    let d = b.describe(m.id, &img, &long()).unwrap();
                    println!("{}: {:.1} s a photo", m.id, t.elapsed().as_secs_f32());
                    let text = d.description.unwrap();
                    assert!(
                        text.len() > 20 && !text.contains('<') && !text.contains('>'),
                        "{text}"
                    );
                    let again = b.describe(m.id, &img, &long()).unwrap();
                    assert_eq!(
                        again.description.as_deref(),
                        Some(text.as_str()),
                        "greedy is repeatable"
                    );
                    let sampled: std::collections::HashSet<String> = (0..3)
                        .map(|_| b.caption(m.id, &img, &long()).unwrap())
                        .collect();
                    assert!(sampled.len() > 1, "sampled captions vary");
                }
                Method::MatchWords => {
                    let scoring = Scoring {
                        threshold: m.keyword_threshold.unwrap_or(0.05),
                        floor: None,
                        max: results::MAX_KEYWORDS,
                        closer: false,
                    };
                    let k = b
                        .match_words(m.id, &Words::Keywords, &scoring, &img, &long())
                        .unwrap();
                    assert_eq!(k.vector.len(), m.dim.unwrap() as usize);
                    let len: f32 = k.vector.iter().map(|x| x * x).sum::<f32>().sqrt();
                    assert!((len - 1.0).abs() < 1e-4);
                    assert!(k.keywords.len() <= results::MAX_KEYWORDS);
                    // The painted lake fixture is not recognised as a lake
                    // by CLIP (#52), so `lake` is not required here.
                    // A tagger's own words: embedded at first use, then
                    // matched like the keywords.
                    let own: Vec<String> = ["lake", "water", "cat", "car"]
                        .iter()
                        .map(|w| (*w).to_owned())
                        .collect();
                    let wide = Scoring {
                        threshold: 0.0,
                        floor: None,
                        max: 2,
                        closer: false,
                    };
                    let t = std::time::Instant::now();
                    let o = b
                        .match_words(m.id, &Words::Own(&own), &wide, &img, &long())
                        .unwrap();
                    println!("{}: own words {:?} in {:?}", m.id, o.keywords, t.elapsed());
                    assert_eq!(o.keywords.len(), 2);
                    assert!(o.keywords.iter().all(|k| own.contains(&k.label)));
                    assert_eq!(o.vector, k.vector, "one picture, one vector");
                }
                Method::Classify | Method::Detect | Method::FindFaces | Method::LocalProgram => {}
            }
            b.unload(m.id);
        }
    }
}
