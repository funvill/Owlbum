//! Tagging for the whole program (docs/07-tagging.md): the chosen models
//! (settings), the install state of each model, the one download thread,
//! and the [`Runtime`] that tags the open album. The shell holds one and
//! its commands call it.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::backend::Deadline;
use super::catalogue::{Catalogue, Family, ModelChoice, Part, Size};
use super::custom;
use super::download::{self, Fetch, Job, Outcome};
use super::hf::{self, HfSearch};
use super::install::{self, InstallState};
use super::meaning::{self, MeaningResult, MeaningState};
use super::ort_fetch::{self, Pin};
use super::runtime::Runtime;
use super::store;
use super::tags::{self, PhotoTags, TagsContext};
use crate::album::Album;
use crate::appdata::AppData;
use crate::error::AppResult;
use crate::events::{Emitter, Event, emit};
use crate::query::QueryEngine;
use crate::text::tagging as words;
use crate::{AppError, ErrorCode};

/// One model as Settings shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ModelInfo {
    pub id: String,
    pub part: Part,
    pub size: Size,
    pub label: String,
    pub bytes: u64,
    pub licence: String,
    pub seconds_per_photo: f32,
    pub state: InstallState,
    pub bytes_present: u64,
    /// The Hugging Face repository.
    pub repo: String,
}

/// The chosen model of each part; null is Off.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TaggingChoice {
    pub describe: Option<String>,
    pub keywords: Option<String>,
    /// A custom model (docs/07-tagging.md, "Custom models").
    pub species: Option<String>,
}

impl TaggingChoice {
    /// The chosen id of a part.
    pub fn of(&self, part: Part) -> Option<&str> {
        match part {
            Part::Describe => self.describe.as_deref(),
            Part::Keywords => self.keywords.as_deref(),
            Part::Species => self.species.as_deref(),
        }
    }
}

/// A download in progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Downloading {
    pub model: String,
    pub received: u64,
    pub total: u64,
}

/// `tagging_models`'s reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ModelsState {
    pub models: Vec<ModelInfo>,
    pub settings: TaggingChoice,
    pub not_working: Vec<Part>,
    pub downloading: Option<Downloading>,
    /// The last download failure.
    pub error: Option<String>,
}

/// The `download_progress` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DownloadProgress {
    pub model: String,
    pub received: u64,
    pub total: u64,
    pub error: Option<String>,
    pub finished: bool,
}

impl Event for DownloadProgress {
    const NAME: &'static str = "download_progress";
}

/// The `runtime_download_progress` event: downloading ONNX Runtime itself
/// (docs/07-tagging.md, "Downloading the runtime").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct RuntimeDownloadProgress {
    pub received: u64,
    pub total: u64,
    /// Why it failed, as a whole sentence.
    pub error: Option<String>,
    pub finished: bool,
}

impl Event for RuntimeDownloadProgress {
    const NAME: &'static str = "runtime_download_progress";
}

struct RuntimeFetch {
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct Running {
    model: &'static ModelChoice,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    received: u64,
    total: u64,
}

#[derive(Default)]
struct Downloads {
    running: Option<Running>,
    error: Option<String>,
    checking: BTreeSet<&'static str>,
    damaged: BTreeSet<&'static str>,
}

/// The custom models the user added, and the catalogue entries made for
/// them (once each; see [`custom::choice`]).
#[derive(Default)]
struct Custom {
    entries: Vec<hf::Entry>,
    choices: Vec<ModelChoice>,
}

struct Inner {
    data: AppData,
    models: PathBuf,
    /// The compiled-in catalogue (or the fake one).
    base: Catalogue,
    /// `base` with the custom models after it.
    catalogue: Mutex<Catalogue>,
    custom: Mutex<Custom>,
    /// The family custom models are run by: the classifier, or the fake
    /// in tests.
    custom_family: Family,
    fetch: Arc<dyn Fetch>,
    emitter: Arc<dyn Emitter>,
    downloads: Mutex<Downloads>,
    stall: Duration,
    runtime_pin: &'static Pin,
    runtime_fetch: Mutex<Option<RuntimeFetch>>,
}

/// Tagging for the program.
#[derive(Clone)]
pub struct Tagging {
    inner: Arc<Inner>,
    runtime: Arc<Runtime>,
}

impl Tagging {
    /// Tagging over `data`'s settings and `<data>/models`.
    pub fn new(
        data: AppData,
        catalogue: Catalogue,
        fetch: Arc<dyn Fetch>,
        emitter: Arc<dyn Emitter>,
        runtime: Runtime,
    ) -> Self {
        let models = data.dir().join("models");
        // Tests run custom models on the fake backend.
        let custom_family = if catalogue.all().iter().any(|m| m.family == Family::Fake) {
            Family::Fake
        } else {
            Family::Classifier
        };
        let entries = custom::load(&models);
        let choices: Vec<ModelChoice> = entries
            .iter()
            .map(|e| custom::choice(e, custom_family))
            .collect();
        let t = Self {
            inner: Arc::new(Inner {
                data,
                models,
                base: catalogue,
                catalogue: Mutex::new(catalogue.with(choices.clone())),
                custom: Mutex::new(Custom { entries, choices }),
                custom_family,
                fetch,
                emitter,
                downloads: Mutex::new(Downloads::default()),
                stall: download::STALL,
                runtime_pin: &ort_fetch::PIN,
                runtime_fetch: Mutex::new(None),
            }),
            runtime: Arc::new(runtime),
        };
        t.apply_choice();
        t
    }

    /// The same with a shorter stall limit, for tests.
    #[must_use]
    pub fn with_stall(self, stall: Duration) -> Self {
        let pin = self.inner.runtime_pin;
        self.rebuilt(stall, pin)
    }

    /// The same with another runtime pin, for tests.
    #[must_use]
    pub fn with_runtime_pin(self, pin: &'static Pin) -> Self {
        let stall = self.inner.stall;
        self.rebuilt(stall, pin)
    }

    fn rebuilt(self, stall: Duration, pin: &'static Pin) -> Self {
        let (entries, choices) = {
            let c = self.custom();
            (c.entries.clone(), c.choices.clone())
        };
        let inner = Inner {
            data: self.inner.data.clone(),
            models: self.inner.models.clone(),
            base: self.inner.base,
            catalogue: Mutex::new(self.catalogue()),
            custom: Mutex::new(Custom { entries, choices }),
            custom_family: self.inner.custom_family,
            fetch: Arc::clone(&self.inner.fetch),
            emitter: Arc::clone(&self.inner.emitter),
            downloads: Mutex::new(Downloads::default()),
            stall,
            runtime_pin: pin,
            runtime_fetch: Mutex::new(None),
        };
        Self {
            inner: Arc::new(inner),
            runtime: self.runtime,
        }
    }

    fn custom(&self) -> MutexGuard<'_, Custom> {
        self.inner.custom.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `<app data>/runtime`, where a downloaded ONNX Runtime goes.
    pub fn runtime_dir(&self) -> PathBuf {
        self.inner.data.dir().join(ort_fetch::RUNTIME_DIR)
    }

    /// `tagging_runtime_download`: downloads ONNX Runtime into
    /// [`Self::runtime_dir`] on its own thread, with
    /// `runtime_download_progress`; when it is in place, tagging starts
    /// again.
    pub fn download_runtime(&self) -> AppResult<()> {
        let mut slot = self
            .inner
            .runtime_fetch
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if slot
            .as_ref()
            .is_some_and(|r| r.thread.as_ref().is_some_and(|t| !t.is_finished()))
        {
            return Err(AppError::new(
                ErrorCode::DownloadBusy,
                words::RUNTIME_DOWNLOAD_BUSY,
            ));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let this = self.clone();
        let flag = Arc::clone(&cancel);
        let thread = std::thread::Builder::new()
            .name("owlbum-runtime-download".into())
            .spawn(move || this.runtime_thread(&flag))
            .map_err(AppError::internal)?;
        *slot = Some(RuntimeFetch {
            cancel,
            thread: Some(thread),
        });
        Ok(())
    }

    fn runtime_thread(&self, cancel: &AtomicBool) {
        let emitter = Arc::clone(&self.inner.emitter);
        let mut last = Instant::now() - Duration::from_secs(1);
        let mut at = (0, 0);
        let mut progress = |received: u64, total: u64| {
            at = (received, total);
            if last.elapsed() >= Duration::from_millis(100) {
                last = Instant::now();
                emit(
                    &*emitter,
                    &RuntimeDownloadProgress {
                        received,
                        total,
                        error: None,
                        finished: false,
                    },
                );
            }
        };
        let dir = self.runtime_dir();
        let outcome = ort_fetch::fetch_runtime(&mut ort_fetch::RuntimeJob {
            pin: self.inner.runtime_pin,
            dir: &dir,
            fetch: &*self.inner.fetch,
            cancel,
            progress: &mut progress,
            stall: self.inner.stall,
        });
        let error = match &outcome {
            Outcome::Failed(reason) => Some(words::runtime_download_failed(reason)),
            _ => None,
        };
        if outcome == Outcome::Done {
            tracing::info!(target: "tagging", "onnx runtime downloaded to {}", dir.display());
            self.runtime.restart();
        } else if let Some(e) = &error {
            tracing::warn!(target: "tagging", "{e}");
        }
        if outcome != Outcome::Cancelled {
            let (received, total) = at;
            emit(
                &*self.inner.emitter,
                &RuntimeDownloadProgress {
                    received: if outcome == Outcome::Done {
                        total
                    } else {
                        received
                    },
                    total,
                    error,
                    finished: true,
                },
            );
        }
    }

    /// `tagging_runtime_download_cancel`: stops the runtime download and
    /// returns when it has stopped.
    pub fn cancel_runtime_download(&self) {
        let running = self
            .inner
            .runtime_fetch
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some(mut r) = running {
            r.cancel.store(true, Ordering::Relaxed);
            if let Some(t) = r.thread.take() {
                let _ = t.join();
            }
        }
    }

    /// `<app data>/models`.
    pub fn models_dir(&self) -> &PathBuf {
        &self.inner.models
    }

    /// The catalogue in use: the compiled-in models and the custom ones.
    pub fn catalogue(&self) -> Catalogue {
        *self
            .inner
            .catalogue
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    /// The queue.
    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    /// The queue, to hold apart from the service.
    pub fn runtime_arc(&self) -> Arc<Runtime> {
        Arc::clone(&self.runtime)
    }

    fn downloads(&self) -> MutexGuard<'_, Downloads> {
        self.inner
            .downloads
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    fn dir(&self, m: &ModelChoice) -> PathBuf {
        install::model_dir(&self.inner.models, m)
    }

    /// The saved choice.
    pub fn choice(&self) -> TaggingChoice {
        self.inner
            .data
            .settings()
            .map(|s| TaggingChoice {
                describe: s.tagging_describe,
                keywords: s.tagging_keywords,
                species: s.tagging_species,
            })
            .unwrap_or_default()
    }

    /// A model's state: the quick reading, with hashing in progress and a
    /// failed check remembered.
    fn state_of(&self, m: &'static ModelChoice) -> InstallState {
        let d = self.downloads();
        if d.checking.contains(m.id) {
            return InstallState::Checking;
        }
        let quick = install::quick_state(&self.dir(m), m);
        if d.damaged.contains(m.id) && quick != InstallState::Ok {
            return InstallState::Damaged;
        }
        quick
    }

    /// The chosen model of a part when it is in the catalogue and `ok`.
    fn chosen_ok(&self, part: Part, choice: &TaggingChoice) -> Option<&'static ModelChoice> {
        let id = choice.of(part)?;
        let m = self.catalogue().get(id).filter(|m| m.part == part)?;
        (install::quick_state(&self.dir(m), m) == InstallState::Ok).then_some(m)
    }

    /// Tells the runtime which models are active.
    fn apply_choice(&self) {
        let choice = self.choice();
        self.runtime
            .set_active(Part::ALL.map(|part| self.chosen_ok(part, &choice)));
    }

    /// `tagging_models`. An `unverified` model is hashed in the background
    /// the first time it is seen.
    pub fn models(&self) -> ModelsState {
        let mut models = Vec::new();
        for m in self.catalogue().all() {
            let mut state = self.state_of(m);
            if state == InstallState::Unverified
                && self
                    .downloads()
                    .running
                    .as_ref()
                    .is_none_or(|r| r.model.id != m.id)
            {
                self.check_in_background(m);
                state = InstallState::Checking;
            }
            models.push(ModelInfo {
                id: m.id.to_owned(),
                part: m.part,
                size: m.size,
                label: m.label.to_owned(),
                bytes: m.bytes(),
                licence: m.licence.as_str().to_owned(),
                seconds_per_photo: m.seconds_per_photo,
                state,
                bytes_present: install::bytes_present(&self.dir(m), m),
                repo: m.repo.to_owned(),
            });
        }
        let d = self.downloads();
        ModelsState {
            models,
            settings: self.choice(),
            not_working: self.runtime.status().not_working,
            downloading: d.running.as_ref().map(|r| Downloading {
                model: r.model.id.to_owned(),
                received: r.received,
                total: r.total,
            }),
            error: d.error.clone(),
        }
    }

    fn check_in_background(&self, m: &'static ModelChoice) {
        if !self.downloads().checking.insert(m.id) {
            return;
        }
        let this = self.clone();
        let spawned = std::thread::Builder::new()
            .name("owlbum-model-check".into())
            .spawn(move || {
                let state = install::verify(&this.dir(m), m, false);
                let mut d = this.downloads();
                d.checking.remove(m.id);
                if state == InstallState::Damaged {
                    d.damaged.insert(m.id);
                }
                drop(d);
                this.apply_choice();
            });
        if spawned.is_err() {
            self.downloads().checking.remove(m.id);
        }
    }

    fn model(&self, id: &str) -> AppResult<&'static ModelChoice> {
        self.catalogue()
            .get(id)
            .ok_or_else(|| AppError::new(ErrorCode::NoSuchModel, words::NO_SUCH_MODEL))
    }

    /// `tagging_download`: starts the download on its own thread.
    pub fn download(&self, id: &str) -> AppResult<()> {
        let m = self.model(id)?;
        let mut d = self.downloads();
        if d.running
            .as_ref()
            .is_some_and(|r| r.thread.as_ref().is_some_and(|t| !t.is_finished()))
        {
            return Err(AppError::new(ErrorCode::DownloadBusy, words::DOWNLOAD_BUSY));
        }
        d.error = None;
        d.damaged.remove(m.id);
        let cancel = Arc::new(AtomicBool::new(false));
        let this = self.clone();
        let flag = Arc::clone(&cancel);
        let thread = std::thread::Builder::new()
            .name("owlbum-model-download".into())
            .spawn(move || this.download_thread(m, &flag))
            .map_err(AppError::internal)?;
        d.running = Some(Running {
            model: m,
            cancel,
            thread: Some(thread),
            received: 0,
            total: m.bytes(),
        });
        Ok(())
    }

    fn download_thread(&self, m: &'static ModelChoice, cancel: &AtomicBool) {
        let dir = self.dir(m);
        // A model that would not load: every file is hashed first.
        if self.runtime.status().not_working.contains(&m.part) {
            install::verify(&dir, m, true);
        }
        let emitter = Arc::clone(&self.inner.emitter);
        let mut last = Instant::now() - Duration::from_secs(1);
        let mut progress = |received: u64, total: u64| {
            if let Some(r) = self.downloads().running.as_mut() {
                r.received = received;
                r.total = total;
            }
            if last.elapsed() >= Duration::from_millis(100) {
                last = Instant::now();
                emit(
                    &*emitter,
                    &DownloadProgress {
                        model: m.id.to_owned(),
                        received,
                        total,
                        error: None,
                        finished: false,
                    },
                );
            }
        };
        let outcome = download::download(&mut Job {
            model: m,
            dir: &dir,
            fetch: &*self.inner.fetch,
            cancel,
            progress: &mut progress,
            stall: self.inner.stall,
        });
        let error = match &outcome {
            Outcome::Failed(reason) => Some(words::download_failed(m.label, reason)),
            _ => None,
        };
        let received = install::bytes_present(&dir, m);
        {
            let mut d = self.downloads();
            d.error.clone_from(&error);
            if let Some(r) = d.running.as_mut() {
                r.received = received;
            }
        }
        if outcome == Outcome::Done {
            self.runtime.clear_not_working();
            self.apply_choice();
        }
        if outcome != Outcome::Cancelled {
            emit(
                &*self.inner.emitter,
                &DownloadProgress {
                    model: m.id.to_owned(),
                    received: if outcome == Outcome::Done {
                        m.bytes()
                    } else {
                        received
                    },
                    total: m.bytes(),
                    error,
                    finished: true,
                },
            );
        }
        // The thread's handle is taken by whoever waits; a finished
        // download leaves no running entry.
        let mut d = self.downloads();
        if d.running
            .as_ref()
            .is_some_and(|r| r.model.id == m.id && !r.cancel.load(Ordering::Relaxed))
        {
            d.running = None;
        }
    }

    /// `tagging_download_cancel`: stops the download and returns when it
    /// has stopped. Cancel is not an error.
    pub fn cancel_download(&self) {
        let running = self.downloads().running.take();
        if let Some(mut r) = running {
            r.cancel.store(true, Ordering::Relaxed);
            if let Some(t) = r.thread.take() {
                let _ = t.join();
            }
        }
    }

    /// `tagging_remove`: cancels its download, unloads it, deletes its
    /// folder, and sets its part to Off if it was chosen. Album results are
    /// kept.
    pub fn remove(&self, id: &str) -> AppResult<()> {
        let m = self.model(id)?;
        if self
            .downloads()
            .running
            .as_ref()
            .is_some_and(|r| r.model.id == m.id)
        {
            self.cancel_download();
        }
        let chosen = self.choice().of(m.part) == Some(m.id);
        self.runtime.unload(m.part);
        if chosen {
            let mut patch = serde_json::Map::new();
            patch.insert(
                format!("tagging.{}", m.part.as_str()),
                serde_json::Value::Null,
            );
            self.inner.data.set_settings(&patch)?;
        }
        install::remove(&self.dir(m))
            .map_err(|e| AppError::internal(format!("removing {}: {e}", m.label)))?;
        {
            let mut d = self.downloads();
            d.damaged.remove(m.id);
        }
        if m.part == Part::Species {
            self.forget_custom(m.id)?;
        }
        self.runtime.clear_not_working();
        self.apply_choice();
        Ok(())
    }

    /// `tagging_set`: saves the choice. Each part takes null or a model of
    /// that part whose state is `ok`.
    pub fn set(&self, choice: TaggingChoice) -> AppResult<TaggingChoice> {
        let refuse = || AppError::new(ErrorCode::ModelNotReady, words::MODEL_NOT_READY);
        for part in Part::ALL {
            if let Some(id) = choice.of(part) {
                let m = self
                    .catalogue()
                    .get(id)
                    .filter(|m| m.part == part)
                    .ok_or_else(refuse)?;
                if self.state_of(m) != InstallState::Ok {
                    return Err(refuse());
                }
            }
        }
        let mut patch = serde_json::Map::new();
        patch.insert("tagging.describe".into(), choice.describe.into());
        patch.insert("tagging.keywords".into(), choice.keywords.into());
        patch.insert("tagging.species".into(), choice.species.into());
        self.inner.data.set_settings(&patch)?;
        self.runtime.clear_not_working();
        self.apply_choice();
        Ok(self.choice())
    }

    /// `tagging_hf_search` (docs/07-tagging.md, "Custom models"): image
    /// classifiers on Hugging Face matching `query`, each with why Owlbum
    /// cannot run it, if it cannot.
    pub fn search_models(&self, query: &str) -> AppResult<HfSearch> {
        let added: Vec<String> = self
            .custom()
            .entries
            .iter()
            .map(|e| e.repo.clone())
            .collect();
        hf::search(&*self.inner.fetch, query, &|repo| {
            added.iter().any(|a| a == repo)
        })
        .map_err(|m| AppError::new(ErrorCode::HfSearchFailed, m))
    }

    /// `tagging_custom_add`: pins `repo` at `revision` (the commit the
    /// search saw) and adds it to the species models, not yet downloaded.
    /// Adding a model already added answers it again.
    pub fn add_model(&self, repo: &str, revision: &str) -> AppResult<ModelInfo> {
        let id = hf::model_id(repo, revision);
        if !self.custom().entries.iter().any(|e| e.id == id) {
            let entry = hf::pin(&*self.inner.fetch, repo, revision)
                .map_err(|m| AppError::new(ErrorCode::ModelNotUsable, m))?;
            let mut c = self.custom();
            if !c.entries.iter().any(|e| e.id == entry.id) {
                let mut entries = c.entries.clone();
                entries.push(entry.clone());
                custom::save(&self.inner.models, &entries)
                    .map_err(|e| AppError::internal(format!("saving the custom models: {e}")))?;
                c.choices
                    .push(custom::choice(&entry, self.inner.custom_family));
                c.entries = entries;
                self.set_catalogue(&c);
            }
        }
        self.models()
            .models
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| AppError::new(ErrorCode::NoSuchModel, words::NO_SUCH_MODEL))
    }

    fn set_catalogue(&self, c: &Custom) {
        *self
            .inner
            .catalogue
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = self.inner.base.with(c.choices.clone());
    }

    /// Drops a custom model from the list and the catalogue.
    fn forget_custom(&self, id: &str) -> AppResult<()> {
        let mut c = self.custom();
        let Some(i) = c.entries.iter().position(|e| e.id == id) else {
            return Ok(());
        };
        let mut entries = c.entries.clone();
        entries.remove(i);
        custom::save(&self.inner.models, &entries)
            .map_err(|e| AppError::internal(format!("saving the custom models: {e}")))?;
        c.entries = entries;
        c.choices.remove(i);
        self.set_catalogue(&c);
        Ok(())
    }

    /// One photo's tags for the details panel.
    pub fn photo_tags(&self, album: &Album, id: i64) -> AppResult<PhotoTags> {
        let choice = self.choice();
        let active = self.runtime.active(Part::Describe).map(|m| m.id);
        let cx = TagsContext {
            catalogue: self.catalogue(),
            chosen: Part::ALL.map(|p| choice.of(p)),
            active_describe: active,
            view_only: album.is_view_only(),
        };
        album.db().read(|c| tags::photo_tags(c, id, &cx))
    }

    /// `tagging_regenerate` (docs/07-tagging.md, "Regenerate"): a new
    /// description for one photo from the active describe model. Answers
    /// the photo's new tags; on every error the old sentence stays.
    pub fn regenerate(&self, album: &Album, id: i64) -> AppResult<PhotoTags> {
        if let Some(m) = album.db().view_only_message() {
            return Err(AppError::new(ErrorCode::ViewOnly, m));
        }
        let m = self
            .runtime
            .active(Part::Describe)
            .ok_or_else(|| AppError::new(ErrorCode::NoDescribeModel, words::NO_DESCRIBE_MODEL))?;
        let (exists, row) = album.db().read(|c| {
            let exists = c
                .query_row(
                    "SELECT 1 FROM photos WHERE id = ?1 AND missing = 0",
                    [id],
                    |_| Ok(()),
                )
                .is_ok();
            Ok((exists, store::row(c, id, m.id)?))
        })?;
        if !exists {
            return Err(AppError::new(
                ErrorCode::PhotoNotFound,
                crate::text::photo::NOT_FOUND,
            ));
        }
        if row.is_none_or(|r| r.status != store::Status::Done) {
            return Err(AppError::new(
                ErrorCode::NotDescribedYet,
                words::not_described_yet(m.label),
            ));
        }
        self.runtime.regenerate(id, m)?;
        self.photo_tags(album, id)
    }

    /// `search_meaning` (docs/07-tagging.md, "Search by meaning"): finds
    /// the photos close in meaning to the free text of the result `token`
    /// names and appends them to it as its meaning segment. A result of the
    /// timeline or the map, or one with no free text, answers `too_short`.
    /// `query_expired` for a token that was dropped.
    pub fn search_meaning(
        &self,
        album: &Album,
        queries: &QueryEngine,
        token: &str,
    ) -> AppResult<MeaningResult> {
        let Some(q) = queries
            .meaning_text(token)?
            .filter(|q| meaning::letters(q) >= meaning::MIN_LETTERS)
        else {
            return Ok(MeaningResult::nothing(MeaningState::TooShort));
        };
        let Some(m) = self.runtime.active(Part::Keywords) else {
            return Ok(MeaningResult::nothing(MeaningState::Off));
        };
        let (Some(dim), Some(threshold)) = (m.dim, m.meaning_threshold) else {
            return Ok(MeaningResult::nothing(MeaningState::Off));
        };
        let started = Instant::now();
        let vector = self
            .runtime
            .text_for(m, meaning::TEXT_LIMIT)
            .ok_or_else(|| format!("{} would not load in time", m.label))
            .and_then(|t| {
                let left = meaning::TEXT_LIMIT.saturating_sub(started.elapsed());
                t.embed(&q, &Deadline::after(left))
                    .map_err(|e| e.to_string())
            })
            .and_then(|v| {
                meaning::unit(v)
                    .filter(|v| v.len() == dim as usize)
                    .ok_or_else(|| "the text vector is unusable".to_owned())
            });
        let vector = match vector {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(target: "tagging", "search by meaning could not turn the text into a vector: {e}");
                return Ok(MeaningResult::nothing(MeaningState::Unavailable));
            }
        };
        let hits: Vec<u32> = album
            .vectors()
            .scores(album, m.id, &vector, threshold)?
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let (count, photos, meaning_start) = queries.append_meaning(album, token, &hits)?;
        tracing::debug!(target: "tagging", "search by meaning took {:?}", started.elapsed());
        Ok(MeaningResult {
            state: MeaningState::Ok,
            count: Some(count),
            photos: Some(photos),
            meaning_start,
        })
    }

    /// Owlbum closes: the download is cancelled and the models unloaded.
    pub fn shutdown(&self) {
        self.cancel_download();
        self.cancel_runtime_download();
        self.runtime.shutdown();
    }
}

#[cfg(test)]
mod tests;
