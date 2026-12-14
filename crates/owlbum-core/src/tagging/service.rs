//! Tagging for the whole program (docs/07-tagging.md): the tagger list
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
use super::catalogue::{Catalogue, Family, Method, ModelChoice, Size};
use super::custom;
use super::download::{self, Fetch, Job, Outcome};
use super::hf::{self, HfSearch};
use super::install::{self, InstallState};
use super::local::{self, ProgramReply};
use super::meaning::{self, MeaningResult, MeaningState};
use super::ort_fetch::{self, Pin};
use super::runtime::{Active, Picture, Runtime, Work};
use super::store;
use super::tagger::{self, Tagger, TaggerDraft, TaggerList, WordList};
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
    /// The method its taggers use.
    pub method: Method,
    /// For a Match words model, the word list it uses unless a tagger
    /// picks another: `keywords` for CLIP, `species` for a CLIP species
    /// model.
    pub words: Option<WordList>,
    /// Whether its taggers keep a vector for each photo, so search by
    /// meaning can use them (a built-in CLIP model or a CLIP species
    /// model).
    pub makes_vectors: bool,
    pub size: Size,
    pub label: String,
    pub bytes: u64,
    pub licence: String,
    pub seconds_per_photo: f32,
    pub state: InstallState,
    pub bytes_present: u64,
    /// The Hugging Face repository, or the folder's name for a model added
    /// from this computer.
    pub repo: String,
    /// Added from a folder on this computer (issue 310): never downloaded.
    pub local: bool,
}

/// The model inspected by Add Model. Its exact revision is used at the
/// later confirmation so a moving branch cannot change the download.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ModelPreview {
    pub model: ModelInfo,
    pub revision: String,
    /// Chosen local folder; null for a Hub model. No files have been copied yet.
    pub folder: Option<String>,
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
    pub taggers: TaggerList,
    /// The ids of taggers whose model is damaged, would not load, or kept
    /// failing.
    pub not_working: Vec<String>,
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
    /// Held while the tagger list is read, changed and saved.
    taggers: Mutex<()>,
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
                taggers: Mutex::new(()),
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
            taggers: Mutex::new(()),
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

    /// The tagger list (docs/07-tagging.md, "Taggers"). The first read
    /// after an upgrade makes it from the three part settings of earlier
    /// versions and saves it; an emptied list stays empty.
    pub fn tagger_list(&self) -> Vec<Tagger> {
        let _guard = self.inner.taggers.lock().unwrap_or_else(|p| p.into_inner());
        self.read_list()
    }

    /// The list as stored, upgraded once. Callers hold `inner.taggers`.
    fn read_list(&self) -> Vec<Tagger> {
        let data = &self.inner.data;
        match data.setting_raw(tagger::SETTING) {
            Ok(Some(v)) => tagger::from_value(&v),
            Ok(None) => {
                let old = |key: &str| {
                    data.setting_raw(key)
                        .ok()
                        .flatten()
                        .and_then(|v| v.as_str().map(str::to_owned))
                };
                let choice = tagger::OldChoice {
                    describe: old(tagger::OLD_SETTINGS[0]),
                    keywords: old(tagger::OLD_SETTINGS[1]),
                    species: old(tagger::OLD_SETTINGS[2]),
                };
                let list = tagger::upgrade(&choice, &self.catalogue());
                if let Err(e) = self.save_list(&list) {
                    tracing::warn!(target: "tagging", "saving the upgraded tagger list: {e}");
                } else {
                    tracing::info!(target: "tagging", "tagger list made from the earlier settings: {} taggers", list.len());
                }
                list
            }
            Err(e) => {
                tracing::warn!(target: "tagging", "reading the tagger list: {e}");
                Vec::new()
            }
        }
    }

    fn save_list(&self, list: &[Tagger]) -> AppResult<()> {
        let mut patch = serde_json::Map::new();
        patch.insert(
            tagger::SETTING.into(),
            serde_json::to_value(list).map_err(AppError::internal)?,
        );
        self.inner.data.set_settings(&patch)?;
        Ok(())
    }

    /// The user's pick for search by meaning.
    fn meaning_choice(&self) -> Option<String> {
        self.inner
            .data
            .setting_raw(tagger::MEANING_SETTING)
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(str::to_owned))
    }

    /// Whether a tagger can serve search by meaning: Match words on a
    /// model that keeps vectors.
    fn can_mean(&self, t: &Tagger) -> bool {
        t.method == Method::MatchWords
            && t.model_id
                .as_deref()
                .and_then(|m| self.catalogue().get(m))
                .is_some_and(ModelChoice::makes_vectors)
    }

    /// The tagger search by meaning uses: the user's pick when it can
    /// serve, else the first that can. Paused taggers and those whose
    /// model is not installed are passed over.
    fn meaning_of(&self, list: &[Tagger], choice: Option<&str>) -> Option<String> {
        let ready = |t: &&Tagger| {
            !t.paused
                && self.can_mean(t)
                && t.model_id
                    .as_deref()
                    .and_then(|m| self.catalogue().get(m))
                    .is_some_and(|m| install::quick_state(&self.dir(m), m) == InstallState::Ok)
        };
        let candidates: Vec<&Tagger> = list.iter().filter(ready).collect();
        // Unless picked, a CLIP species model serves only when no built-in
        // CLIP model can: it reads taxonomy better than plain text.
        let species_model = |t: &&&Tagger| {
            t.model_id
                .as_deref()
                .and_then(|m| self.catalogue().get(m))
                .is_some_and(|m| m.family == Family::ClipSpecies)
        };
        candidates
            .iter()
            .find(|t| Some(t.id.as_str()) == choice)
            .or_else(|| candidates.iter().find(|t| !species_model(t)))
            .or_else(|| candidates.first())
            .map(|t| t.id.clone())
    }

    /// `tagging_taggers`: the list, and the tagger search by meaning uses.
    pub fn taggers(&self) -> TaggerList {
        let list = self.tagger_list();
        let choice = self.meaning_choice();
        TaggerList {
            meaning: self.meaning_of(&list, choice.as_deref()),
            meaning_choice: choice,
            taggers: list,
        }
    }

    /// Changes the list under its lock, saves it, and tells the runtime.
    fn change_list(
        &self,
        f: impl FnOnce(&mut Vec<Tagger>) -> AppResult<()>,
    ) -> AppResult<TaggerList> {
        {
            let _guard = self.inner.taggers.lock().unwrap_or_else(|p| p.into_inner());
            let mut list = self.read_list();
            f(&mut list)?;
            self.save_list(&list)?;
        }
        self.runtime.clear_not_working();
        self.apply_choice();
        Ok(self.taggers())
    }

    fn no_such_tagger() -> AppError {
        AppError::new(ErrorCode::NoSuchTagger, words::NO_SUCH_TAGGER)
    }

    /// `tagging_tagger_add`: adds a tagger at the end of the list. A tagger
    /// that does the job of one of earlier versions' parts takes that
    /// part's id when no tagger has it, so its results are reused.
    /// Errors: `tagger_invalid`.
    pub fn add_tagger(&self, draft: &TaggerDraft) -> AppResult<TaggerList> {
        let catalogue = self.catalogue();
        self.change_list(|list| {
            let d = tagger::check(draft, list, &catalogue)?;
            let model = d.model_id.as_deref().and_then(|m| catalogue.get(m));
            let id = model
                .and_then(|m| tagger::fixed_id(d.method, d.options.words, m))
                .filter(|f| !list.iter().any(|t| t.id == *f))
                .map_or_else(|| tagger::new_id(list), str::to_owned);
            list.push(Tagger {
                id,
                name: d.name,
                method: d.method,
                model_id: d.model_id,
                options: d.options,
                paused: false,
            });
            Ok(())
        })
    }

    /// `tagging_tagger_update`: changes a tagger's name, method, model or
    /// options; its id and pause stay. Rows already written keep their
    /// results. Errors: `no_such_tagger`, `tagger_invalid`.
    pub fn update_tagger(&self, id: &str, draft: &TaggerDraft) -> AppResult<TaggerList> {
        let catalogue = self.catalogue();
        self.change_list(|list| {
            let i = list
                .iter()
                .position(|t| t.id == id)
                .ok_or_else(Self::no_such_tagger)?;
            let others: Vec<Tagger> = list.iter().filter(|t| t.id != id).cloned().collect();
            let d = tagger::check(draft, &others, &catalogue)?;
            let t = &mut list[i];
            t.name = d.name;
            t.method = d.method;
            t.model_id = d.model_id;
            t.options = d.options;
            Ok(())
        })
    }

    /// `tagging_tagger_remove`: drops a tagger from the list. Album results
    /// are kept. Errors: `no_such_tagger`.
    pub fn remove_tagger(&self, id: &str) -> AppResult<TaggerList> {
        let out = self.change_list(|list| {
            let before = list.len();
            list.retain(|t| t.id != id);
            if list.len() == before {
                return Err(Self::no_such_tagger());
            }
            Ok(())
        })?;
        if out.meaning_choice.as_deref() == Some(id) {
            return self.set_meaning(None);
        }
        Ok(out)
    }

    /// `tagging_tagger_move`: moves a tagger to place `to` (0 is first;
    /// past the end is last). Errors: `no_such_tagger`.
    pub fn move_tagger(&self, id: &str, to: usize) -> AppResult<TaggerList> {
        self.change_list(|list| {
            let i = list
                .iter()
                .position(|t| t.id == id)
                .ok_or_else(Self::no_such_tagger)?;
            let t = list.remove(i);
            list.insert(to.min(list.len()), t);
            Ok(())
        })
    }

    /// `tagging_tagger_pause`: pauses or resumes one tagger; saved.
    /// Errors: `no_such_tagger`.
    pub fn pause_tagger(&self, id: &str, paused: bool) -> AppResult<TaggerList> {
        self.change_list(|list| {
            let t = list
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or_else(Self::no_such_tagger)?;
            t.paused = paused;
            Ok(())
        })
    }

    /// `tagging_tagger_meaning`: the tagger search by meaning uses, or null
    /// for the first that can. Errors: `no_such_tagger`, `tagger_invalid`
    /// (field `meaning`) for a tagger that cannot serve.
    pub fn set_meaning(&self, id: Option<&str>) -> AppResult<TaggerList> {
        if let Some(id) = id {
            let list = self.tagger_list();
            let t = list
                .iter()
                .find(|t| t.id == id)
                .ok_or_else(Self::no_such_tagger)?;
            if !self.can_mean(t) {
                return Err(
                    AppError::new(ErrorCode::TaggerInvalid, words::TAGGER_MEANING_WRONG)
                        .with_details(serde_json::json!({ "field": "meaning" })),
                );
            }
        }
        let mut patch = serde_json::Map::new();
        patch.insert(tagger::MEANING_SETTING.into(), id.map(str::to_owned).into());
        self.inner.data.set_settings(&patch)?;
        Ok(self.taggers())
    }

    /// The active tagger search by meaning uses, if it works now.
    fn meaning_tagger(&self) -> Option<Active> {
        let list = self.tagger_list();
        let id = self.meaning_of(&list, self.meaning_choice().as_deref())?;
        self.runtime.active().into_iter().find(|a| a.id == id)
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

    /// A tagger as the runtime runs it, when it is not paused and its
    /// model is in the catalogue, of its method, and `ok`.
    fn active_of(&self, t: &Tagger) -> Option<Active> {
        if t.paused {
            return None;
        }
        if t.method == Method::LocalProgram {
            return Active::program(t);
        }
        let m = self
            .catalogue()
            .get(t.model_id.as_deref()?)
            .filter(|m| m.method == t.method)?;
        if install::quick_state(&self.dir(m), m) != InstallState::Ok {
            return None;
        }
        Some(Active::of(t, m)?.with_second_look(self.installed_clip()))
    }

    /// The built-in CLIP model on this computer, the smaller one first.
    fn installed_clip(&self) -> Option<&'static ModelChoice> {
        self.catalogue()
            .all()
            .iter()
            .filter(|m| m.family == Family::Clip)
            .find(|m| install::quick_state(&self.dir(m), m) == InstallState::Ok)
    }

    /// Tells the runtime which taggers are active.
    fn apply_choice(&self) {
        let active = self
            .tagger_list()
            .iter()
            .filter_map(|t| self.active_of(t))
            .collect();
        self.runtime.set_active(active);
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
                method: m.method,
                words: tagger::words_for(None, m),
                makes_vectors: m.makes_vectors(),
                size: m.size,
                label: m.label.to_owned(),
                bytes: m.bytes(),
                licence: m.licence.as_str().to_owned(),
                seconds_per_photo: m.seconds_per_photo,
                state,
                bytes_present: install::bytes_present(&self.dir(m), m),
                repo: m.repo.to_owned(),
                local: self.is_local(m.id),
            });
        }
        let d = self.downloads();
        ModelsState {
            models,
            taggers: self.taggers(),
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
        if self.is_local(m.id) {
            return Err(AppError::new(
                ErrorCode::ModelNotUsable,
                words::LOCAL_ADD_AGAIN,
            ));
        }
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
        let not_working = self.runtime.status().not_working;
        if self
            .tagger_list()
            .iter()
            .any(|t| t.model_id.as_deref() == Some(m.id) && not_working.contains(&t.id))
        {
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
        // The thread's handle is taken by whoever waits; a finished
        // download leaves no running entry. It goes before the event, so
        // whoever hears `finished` can start the next one (issue 329).
        {
            let mut d = self.downloads();
            if d.running
                .as_ref()
                .is_some_and(|r| r.model.id == m.id && !r.cancel.load(Ordering::Relaxed))
            {
                d.running = None;
            }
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
    /// folder, and drops the taggers that use it from the list. Album
    /// results are kept.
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
        self.runtime.unload(m.id);
        {
            let _guard = self.inner.taggers.lock().unwrap_or_else(|p| p.into_inner());
            let mut list = self.read_list();
            let before = list.len();
            list.retain(|t| t.model_id.as_deref() != Some(m.id));
            if list.len() != before {
                self.save_list(&list)?;
            }
            // A pick that left the list is forgotten.
            if let Some(pick) = self.meaning_choice()
                && !list.iter().any(|t| t.id == pick)
            {
                let mut patch = serde_json::Map::new();
                patch.insert(tagger::MEANING_SETTING.into(), serde_json::Value::Null);
                self.inner.data.set_settings(&patch)?;
            }
        }
        install::remove(&self.dir(m))
            .map_err(|e| AppError::internal(format!("removing {}: {e}", m.label)))?;
        {
            let mut d = self.downloads();
            d.damaged.remove(m.id);
        }
        if self.custom().entries.iter().any(|e| e.id == m.id) {
            self.forget_custom(m.id)?;
        }
        self.runtime.clear_not_working();
        self.apply_choice();
        Ok(())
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

    /// Inspect a pasted Hub link without installing or saving anything.
    pub fn inspect_model(&self, source: &str) -> AppResult<ModelPreview> {
        let e = hf::inspect(&*self.inner.fetch, source)
            .map_err(|m| AppError::new(ErrorCode::ModelNotUsable, m))?;
        Ok(self.preview_entry(e, None))
    }

    /// Inspect a local folder without copying any model files.
    pub fn inspect_model_folder(&self, folder: &std::path::Path) -> AppResult<ModelPreview> {
        let e = custom::inspect_folder(folder)
            .map_err(|m| AppError::new(ErrorCode::ModelNotUsable, m))?;
        let stamp = Self::folder_stamp(&e);
        let mut preview = self.preview_entry(e, Some(folder.to_string_lossy().into_owned()));
        preview.revision = stamp;
        Ok(preview)
    }

    fn folder_stamp(e: &hf::Entry) -> String {
        use sha2::{Digest, Sha256};
        install::hex(&Sha256::digest(serde_json::to_vec(e).unwrap_or_default()))
    }

    fn preview_entry(&self, e: hf::Entry, folder: Option<String>) -> ModelPreview {
        let clip = e.kind == hf::Kind::Clip;
        let existing = self.models().models.into_iter().find(|m| m.id == e.id);
        let model = existing.unwrap_or_else(|| ModelInfo {
            id: e.id.clone(),
            method: if e.kind == hf::Kind::Detector {
                Method::Detect
            } else if clip {
                Method::MatchWords
            } else {
                Method::Classify
            },
            words: clip.then_some(WordList::Species),
            makes_vectors: clip,
            size: Size::Smaller,
            label: e.repo.clone(),
            bytes: e.files.iter().map(|f| f.bytes).sum(),
            licence: e.licence.clone(),
            seconds_per_photo: 0.1,
            state: InstallState::Absent,
            bytes_present: 0,
            repo: e.repo,
            local: folder.is_some(),
        });
        ModelPreview {
            model,
            revision: e.revision,
            folder,
        }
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

    /// Import only the local model whose contents the user previewed.
    pub fn add_inspected_folder(
        &self,
        folder: &std::path::Path,
        revision: &str,
    ) -> AppResult<ModelInfo> {
        let inspected = custom::inspect_folder(folder)
            .map_err(|m| AppError::new(ErrorCode::ModelNotUsable, m))?;
        if Self::folder_stamp(&inspected) != revision {
            return Err(AppError::new(
                ErrorCode::ModelNotUsable,
                words::LOCAL_CHANGED,
            ));
        }
        self.add_folder_checked(folder, Some(&inspected))
    }

    /// True for a custom model added from a folder on this computer.
    fn is_local(&self, id: &str) -> bool {
        self.custom()
            .entries
            .iter()
            .any(|e| e.id == id && e.source == hf::Source::Local)
    }

    /// `tagging_custom_add_folder` (issue 310): checks a model folder on
    /// this computer, copies its files into the models folder, vouches for
    /// them, and adds it to the species models, ready to use. Adding the
    /// same files again answers the model already added.
    ///
    /// # Errors
    ///
    /// `model_not_usable` with the sentence to show.
    pub fn add_folder(&self, folder: &std::path::Path) -> AppResult<ModelInfo> {
        self.add_folder_checked(folder, None)
    }

    fn add_folder_checked(
        &self,
        folder: &std::path::Path,
        expected: Option<&hf::Entry>,
    ) -> AppResult<ModelInfo> {
        let entry = custom::from_folder(folder, &self.inner.models)
            .map_err(|m| AppError::new(ErrorCode::ModelNotUsable, m))?;
        if expected.is_some_and(|e| e != &entry) {
            return Err(AppError::new(
                ErrorCode::ModelNotUsable,
                words::LOCAL_CHANGED,
            ));
        }
        let id = entry.id.clone();
        let mut c = self.custom();
        if !c.entries.iter().any(|e| e.id == id) {
            let mut entries = c.entries.clone();
            entries.push(entry.clone());
            custom::save(&self.inner.models, &entries)
                .map_err(|e| AppError::internal(format!("saving the custom models: {e}")))?;
            c.choices
                .push(custom::choice(&entry, self.inner.custom_family));
            c.entries = entries;
            self.set_catalogue(&c);
        }
        drop(c);
        // Hashed while copying: vouched for at once, so it is ready.
        if let Some(m) = self.catalogue().get(&id) {
            let dir = self.dir(m);
            for f in m.files {
                let _ = install::vouch(&dir, m, f);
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

    /// `tagging_program_test` (docs/07-tagging.md, "Local program"): runs
    /// a Local program, as given and not yet saved, on one photo of the
    /// open album, and answers its reply. Nothing is written.
    ///
    /// # Errors
    ///
    /// `tagger_invalid` (field `program` or `time_limit`) for a program
    /// that cannot be saved; `photo_not_found`; `program_failed` with the
    /// sentence the tagger's failed row would hold.
    pub fn test_program(&self, id: i64, draft: &TaggerDraft) -> AppResult<ProgramReply> {
        let mut d = draft.clone();
        d.method = Method::LocalProgram;
        if d.name.trim().is_empty() {
            // The name is not what is tested.
            d.name = "Test".into();
        }
        let d = tagger::check(&d, &[], &self.catalogue())?;
        let work = self
            .runtime
            .album_work()
            .ok_or_else(|| AppError::new(ErrorCode::PhotoNotFound, words::PROGRAM_NO_ALBUM))?;
        let (rgb, name) = match work.pictures.picture(id) {
            Picture::Ready(rgb, name) => (rgb, name),
            Picture::Gone => {
                return Err(AppError::new(
                    ErrorCode::PhotoNotFound,
                    crate::text::photo::NOT_FOUND,
                ));
            }
            Picture::Unreadable(_) => {
                return Err(AppError::new(
                    ErrorCode::ProgramFailed,
                    words::COULD_NOT_READ_PHOTO,
                ));
            }
        };
        let path = work.pictures.path(id);
        let Some(program) = d.options.program.as_ref() else {
            return Err(AppError::new(
                ErrorCode::TaggerInvalid,
                words::PROGRAM_NEEDED,
            ));
        };
        let title = crate::info::travel::title_of(&work.album, id).unwrap_or_default();
        let input = local::Input {
            rgb: &rgb,
            path: path.as_deref(),
            name: &name,
            title: &title,
        };
        let deadline = Deadline::after(local::time_limit(d.options.time_limit));
        let scoring = local::scoring(d.options.threshold, d.options.max_labels);
        local::run(program, &input, &deadline, &scoring).map_err(|f| {
            let message = match f {
                local::Failure::Failed(m) => m,
                local::Failure::Timeout | local::Failure::Stopped => {
                    words::PROGRAM_TIMEOUT.to_owned()
                }
            };
            AppError::new(ErrorCode::ProgramFailed, message)
        })
    }

    /// One photo's tags for the details panel.
    pub fn photo_tags(&self, album: &Album, id: i64) -> AppResult<PhotoTags> {
        let list = self.tagger_list();
        let cx = TagsContext {
            catalogue: self.catalogue(),
            taggers: &list,
            active_taggers: self
                .runtime
                .active()
                .into_iter()
                .map(|a| (a.id, a.model.id.to_owned()))
                .collect(),
            view_only: album.is_view_only(),
        };
        album.db().read(|c| tags::photo_tags(c, id, &cx))
    }

    /// The named active tagger, or the first Describe tagger for the
    /// original description-only command.
    fn regenerate_tagger(&self, id: Option<&str>) -> Option<Active> {
        self.runtime
            .active()
            .into_iter()
            .find(|a| id.map_or(a.work == Work::Describe, |id| a.id == id))
    }

    /// `tagging_regenerate` (docs/07-tagging.md, "Regenerate"): a new
    /// description for one photo from a describe tagger (`tagger`, or the
    /// first active one). Answers the photo's new tags; on every error the
    /// old sentence stays.
    pub fn regenerate(&self, album: &Album, id: i64, tagger: Option<&str>) -> AppResult<PhotoTags> {
        self.regenerate_request(album, id, tagger, false)
    }

    /// Explicitly run one tagger on one photo, even before Start tagging.
    pub fn rerun(&self, album: &Album, id: i64, tagger: &str) -> AppResult<PhotoTags> {
        self.regenerate_request(album, id, Some(tagger), true)
    }

    fn regenerate_request(
        &self,
        album: &Album,
        id: i64,
        tagger: Option<&str>,
        full: bool,
    ) -> AppResult<PhotoTags> {
        if let Some(m) = album.db().view_only_message() {
            return Err(AppError::new(ErrorCode::ViewOnly, m));
        }
        let t = self.regenerate_tagger(tagger).ok_or_else(|| {
            if tagger.is_some() {
                AppError::new(ErrorCode::ModelLoadFailed, words::TAGGER_NOT_READY)
            } else {
                AppError::new(ErrorCode::NoDescribeModel, words::NO_DESCRIBE_MODEL)
            }
        })?;
        let m = t.model;
        let (exists, row) = album.db().read(|c| {
            let exists = c
                .query_row(
                    "SELECT 1 FROM photos WHERE id = ?1 AND missing = 0",
                    [id],
                    |_| Ok(()),
                )
                .is_ok();
            Ok((exists, store::row(c, id, &t.id, m.id)?))
        })?;
        if !exists {
            return Err(AppError::new(
                ErrorCode::PhotoNotFound,
                crate::text::photo::NOT_FOUND,
            ));
        }
        let done = row
            .as_ref()
            .is_some_and(|r| r.status == store::Status::Done);
        if !done && tagger.is_none() {
            return Err(AppError::new(
                ErrorCode::NotDescribedYet,
                words::not_described_yet(m.label),
            ));
        }
        self.runtime
            .regenerate_with(id, &t, full || t.work != Work::Describe || !done)?;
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
        let Some(m) = self.meaning_tagger().map(|a| a.model) else {
            return Ok(MeaningResult::nothing(MeaningState::Off));
        };
        let Some(threshold) = m.meaning_threshold.filter(|_| m.makes_vectors()) else {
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
                    .filter(|v| m.dim.is_none_or(|dim| v.len() == dim as usize))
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
