//! The backend trait (docs/07-tagging.md, "The backend trait"): everything
//! that runs a model sits behind [`TagBackend`], so the queue, the commands
//! and search are tested with the fake in [`super::fake`].

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use image::RgbImage;

use super::catalogue::ModelChoice;
use super::results::{Classified, Described, Keyworded, Scoring};

/// The picture given to a model.
pub struct TagImage<'a> {
    pub rgb: &'a RgbImage,
    /// The file name, for logs and for the fake.
    pub name: &'a str,
}

/// Why a model call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    /// The model would not load.
    Load(String),
    /// This picture could not be handled; it becomes a failed row.
    Photo(String),
    /// The model is not loaded, or the run panicked.
    Lost(String),
    /// The run passed its time limit.
    Timeout,
    /// A word list made in slices paused, its progress kept: ask again
    /// ([`Deadline::pausing`]).
    NotYet { done: usize, total: usize },
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackendError::Load(m) => write!(f, "load failed: {m}"),
            BackendError::Photo(m) => write!(f, "{m}"),
            BackendError::Lost(m) => write!(f, "lost: {m}"),
            BackendError::Timeout => write!(f, "timed out"),
            BackendError::NotYet { done, total } => write!(f, "paused at {done} of {total}"),
        }
    }
}

/// When a run must end: a time, or earlier when it is told to stop (the
/// album closed). Checked between steps; the ONNX backend also ends a run
/// in progress through ONNX Runtime's run options.
#[derive(Debug, Clone)]
pub struct Deadline {
    end: Instant,
    stop: Arc<AtomicBool>,
    /// When a long job that keeps its progress should pause ([`Self::pausing`]).
    pause: Option<(Instant, Arc<AtomicBool>)>,
}

impl Deadline {
    /// A deadline `limit` from now that `stop` can bring forward.
    pub fn new(limit: Duration, stop: Arc<AtomicBool>) -> Self {
        Self {
            end: Instant::now() + limit,
            stop,
            pause: None,
        }
    }

    /// The same deadline, for a job that can pause between its steps and go
    /// on later: it is asked to after `slice`, or as soon as `wanted` is set
    /// because something else waits (a word list, issue 329).
    pub fn pausing(self, slice: Duration, wanted: Arc<AtomicBool>) -> Self {
        Self {
            pause: Some((Instant::now() + slice, wanted)),
            ..self
        }
    }

    /// True once a job that can go on later should pause.
    pub fn pause_due(&self) -> bool {
        self.pause
            .as_ref()
            .is_some_and(|(t, wanted)| wanted.load(Ordering::Relaxed) || Instant::now() >= *t)
    }

    /// A deadline nothing else can stop.
    pub fn after(limit: Duration) -> Self {
        Self::new(limit, Arc::new(AtomicBool::new(false)))
    }

    /// True once the time has passed or the run was told to stop.
    pub fn expired(&self) -> bool {
        self.stopped() || Instant::now() >= self.end
    }

    /// True when the run was told to stop (not a timeout).
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// `Err(Timeout)` once expired, for `?` between steps.
    pub fn check(&self) -> Result<(), BackendError> {
        if self.expired() {
            Err(BackendError::Timeout)
        } else {
            Ok(())
        }
    }

    /// How long is left.
    pub fn remaining(&self) -> Duration {
        self.end.saturating_duration_since(Instant::now())
    }
}

/// Turns search text into a unit vector. Safe to call from another thread
/// while the tagging thread runs a picture.
pub trait TextEmbedder: Send + Sync {
    fn embed(&self, text: &str, deadline: &Deadline) -> Result<Vec<f32>, BackendError>;
}

/// The word list a Match words run compares the picture with
/// (docs/07-tagging.md, "Taggers").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Words<'a> {
    /// The built-in 564 keywords: embedded when a built-in CLIP model
    /// loads, and by `prepare` (cached on disk) on a CLIP species model.
    Keywords,
    /// The built-in species list (31,344 names), embedded by `prepare` the
    /// first time and cached on disk for each model.
    Species,
    /// A tagger's own words, embedded at their first use and kept while the
    /// model stays loaded.
    Own(&'a [String]),
}

/// Runs models. A model is loaded once, whatever number of taggers use it,
/// and is named by its id.
pub trait TagBackend: Send {
    /// Object detection: scores, boxes and counts, without a caption.
    /// `looker` is a loaded CLIP model that looks at each box again, with
    /// [`super::second_look::prompts`] ready on it.
    fn detect(
        &mut self,
        model: &str,
        _looker: Option<&str>,
        _scoring: &Scoring,
        _image: &TagImage,
        _deadline: &Deadline,
    ) -> Result<Described, BackendError> {
        Err(BackendError::Lost(format!(
            "{model} is not an object detector"
        )))
    }
    /// Loads `model` from the files in `dir`. A CLIP model embeds the
    /// keyword vocabulary here; other lists are made ready by `prepare`.
    fn load(
        &mut self,
        model: &'static ModelChoice,
        dir: &Path,
        threads: usize,
        deadline: &Deadline,
    ) -> Result<(), BackendError>;
    /// Drops a model, if it is loaded.
    fn unload(&mut self, model: &str);
    /// The loaded models' ids.
    fn loaded(&self) -> Vec<&'static str>;
    /// Whether a model is loaded.
    fn is_loaded(&self, model: &str) -> bool {
        self.loaded().contains(&model)
    }
    /// Describe: a greedy caption, then objects.
    fn describe(
        &mut self,
        model: &str,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Described, BackendError>;
    /// A sampled caption only, for Regenerate.
    fn caption(
        &mut self,
        model: &str,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<String, BackendError>;
    /// Match words: the words of the list that match, and the picture's
    /// vector (empty for a model whose vectors are not kept).
    fn match_words(
        &mut self,
        model: &str,
        words: &Words<'_>,
        scoring: &Scoring,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Keyworded, BackendError>;
    /// Makes `words` ready on the loaded `model` (issue 290): embeds the
    /// list with the model's text encoder, or reads its cache. The first
    /// time it can be long (31,344 species names), so the queue runs it
    /// before the photo, with the species list's limit; a stopped run
    /// goes on from where it stopped next time. Models that need nothing
    /// answer at once.
    fn prepare(
        &mut self,
        model: &str,
        words: &Words<'_>,
        deadline: &Deadline,
    ) -> Result<(), BackendError> {
        let _ = (model, words, deadline);
        Ok(())
    }
    /// Whether `words` is ready on `model`, so no prepare is needed.
    fn prepared(&self, model: &str, words: &Words<'_>) -> bool {
        let _ = (model, words);
        true
    }
    /// Classify: the best of the classifier's own labels, and where Look
    /// closer found them.
    fn classify(
        &mut self,
        model: &str,
        scoring: &Scoring,
        image: &TagImage,
        deadline: &Deadline,
    ) -> Result<Classified, BackendError>;
    /// A loaded CLIP model's text side, for search by meaning (a CLIP
    /// species model's opens at its first use).
    fn text_embedder(&self, model: &str) -> Option<Arc<dyn TextEmbedder>>;
}

/// Why the runtime itself would not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartError {
    /// Shown as "The model runtime would not start: {reason}".
    pub reason: String,
    /// Its library was not found: the tagging bar offers to download it
    /// (docs/07-tagging.md, "Downloading the runtime").
    pub missing: bool,
}

impl From<String> for StartError {
    fn from(reason: String) -> Self {
        Self {
            reason,
            missing: false,
        }
    }
}

/// Makes a backend for a new tagging thread. Fails when the runtime itself
/// cannot start.
pub type BackendFactory = Arc<dyn Fn() -> Result<Box<dyn TagBackend>, StartError> + Send + Sync>;
