//! The tagging thread and its queue (docs/07-tagging.md, "The tagging
//! queue", "Loading and unloading", "Status and the `tagging_progress`
//! event").
//!
//! One thread serves the open album: it loads the models of the active
//! taggers (each model once, whatever number of taggers use it), tags one
//! photo at a time once Start tagging is pressed (the focus list first,
//! then scan order), sends the rows to the album's writer, and keeps the
//! counts the page sees. Everything that runs a model goes through a
//! [`TagBackend`], so the queue is tested with the fake one.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use image::RgbImage;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::backend::{
    BackendError, BackendFactory, Deadline, TagBackend, TagImage, TextEmbedder, Words,
};
use super::catalogue::{Method, ModelChoice};
use super::install;
use super::local::{self, Program};
use super::results::{self, Scoring};
use super::second_look;
use super::store::{self, TagRow};
use super::tagger::{self, Tagger, WordList};
use super::zeroshot;
use crate::album::{Album, AlbumChanged, ChangeReason};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::events::{Emitter, Event, emit};
use crate::text::tagging as words;

/// Three losses in a row stop a tagger.
pub const MAX_LOSSES: u32 = 3;
/// The most ids kept from a focus list.
pub const MAX_FOCUS: usize = 1000;

/// Time limits of "Timeouts", and the idle unload. Tests shorten them.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub load: Duration,
    /// A CLIP species model's first load, which embeds the species list
    /// ("Custom models"); it can be stopped and resumes.
    pub species_list: Duration,
    /// How long a word list is made ready for before the queue looks for
    /// something else to do first (Regenerate, new photos; issue 329).
    pub list_slice: Duration,
    pub describe: Duration,
    pub keywords: Duration,
    /// One custom classifier run ("Custom models").
    pub species: Duration,
    /// One sampled caption (Regenerate).
    pub caption: Duration,
    /// A run that has not returned this long after it was asked to end
    /// writes the tagging thread off ("Timeouts", step 3).
    pub stuck: Duration,
    pub idle_unload: Duration,
    /// `album_changed { reason: "tags" }` at most this often while tagging.
    pub tags_event: Duration,
    /// `tagging_progress` at most this often while only the counts move.
    pub progress_event: Duration,
}

/// How many classifier runs a Look closer photo's time limit allows
/// (issue 310): the whole photo and its parts, with room to spare.
const CLOSER_RUNS: u32 = 40;

impl Default for Limits {
    fn default() -> Self {
        Self {
            load: Duration::from_secs(180),
            species_list: Duration::from_secs(2 * 60 * 60),
            list_slice: Duration::from_secs(20),
            // A caption and the object detection, 120 s each.
            describe: Duration::from_secs(240),
            keywords: Duration::from_secs(30),
            species: Duration::from_secs(30),
            caption: Duration::from_secs(120),
            stuck: Duration::from_secs(30),
            idle_unload: Duration::from_secs(300),
            tags_event: Duration::from_secs(5),
            progress_event: Duration::from_millis(250),
        }
    }
}

/// The `tagging_progress` event, and `tagging_status`'s reply.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TaggingProgress {
    /// Eligible photos, when a model is active; else 0.
    pub total: u64,
    /// Of those, photos where every active model has a done row.
    pub done: u64,
    /// Of those, photos where some active model has a failed row.
    pub failed: u64,
    pub paused: bool,
    /// The user asked to tag this album (Start tagging) since it opened:
    /// until then the queue tags nothing (owner's feedback on 0.2.4,
    /// #299).
    pub started: bool,
    /// Tagging, or loading a model in order to tag.
    pub running: bool,
    /// The ids of taggers whose model is damaged, would not load, or kept
    /// failing.
    pub not_working: Vec<String>,
    /// Why tagging stopped by itself.
    pub problem: Option<String>,
    /// ONNX Runtime's library was not found: the bar offers to download
    /// it. Set with `problem` when every tagger needs a model; alone, while
    /// Local programs keep tagging, when some do not (#298).
    pub runtime_missing: bool,
    /// The step the queue is at, when the work takes more than one
    /// (issue 329); None when there is one step, which the counts tell.
    pub step: Option<TaggingStep>,
}

/// One step of the work: the fast taggers go over the whole album first,
/// then the slow ones, then those whose word list must be made ready.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct TaggingStep {
    /// 1 for the first step, of `of`.
    pub number: u32,
    pub of: u32,
    /// The names of its taggers.
    pub taggers: Vec<String>,
    /// Making a word list ready: `done` and `total` count its names, not
    /// photos.
    pub preparing: bool,
    pub done: u64,
    pub total: u64,
}

impl Event for TaggingProgress {
    const NAME: &'static str = "tagging_progress";
}

/// The word list of an active Match words tagger.
#[derive(Debug, Clone, PartialEq)]
pub enum List {
    Keywords,
    Species,
    Own(Arc<Vec<String>>),
}

impl List {
    fn words(&self) -> Words<'_> {
        match self {
            List::Keywords => Words::Keywords,
            List::Species => Words::Species,
            List::Own(w) => Words::Own(w),
        }
    }
}

/// What an active tagger runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Work {
    Describe,
    MatchWords(List, Scoring),
    Classify(Scoring),
    Detect(Scoring),
    /// A Local program: what to run, its time limit, how labels are kept.
    Program(Arc<Program>, Duration, Scoring),
}

/// A tagger as the tagging thread runs it: one of the list whose model is
/// in the catalogue and installed, and which is not paused.
#[derive(Debug, Clone, PartialEq)]
pub struct Active {
    pub id: String,
    pub name: String,
    pub model: &'static ModelChoice,
    pub work: Work,
    /// The hash of its options ([`tagger::options_hash`]): its rows are
    /// stamped with it, and a row with another is made again (issue 289).
    pub options_hash: String,
    /// The CLIP model that looks at each box again (issue 359).
    pub looker: Option<&'static ModelChoice>,
}

impl Active {
    /// The tagger `t` on `model`; None for a method the thread cannot run.
    pub fn of(t: &Tagger, model: &'static ModelChoice) -> Option<Self> {
        let scoring = tagger::scoring(t, model);
        let work = match t.method {
            Method::Describe => Work::Describe,
            Method::MatchWords => {
                let list = match tagger::words_for(t.options.words, model)? {
                    WordList::Keywords => List::Keywords,
                    WordList::Species => List::Species,
                    WordList::Own => List::Own(Arc::new(t.options.own_words.clone())),
                };
                Work::MatchWords(list, scoring)
            }
            Method::Classify => Work::Classify(scoring),
            Method::Detect | Method::FindFaces => Work::Detect(scoring),
            Method::LocalProgram => Work::Program(
                Arc::new(t.options.program.clone()?),
                local::time_limit(t.options.time_limit),
                scoring,
            ),
        };
        Some(Self {
            id: t.id.clone(),
            name: t.name.clone(),
            model,
            work,
            options_hash: tagger::options_hash(t, model),
            looker: None,
        })
    }

    /// An object detector's boxes are looked at again by `clip`. Which CLIP
    /// model it is does not count for the hash: only that there is one.
    pub fn with_second_look(mut self, clip: Option<&'static ModelChoice>) -> Self {
        if self.model.method == Method::Detect && clip.is_some() {
            self.looker = clip;
            self.options_hash = format!("{}-{}", self.options_hash, second_look::VERSION);
        }
        self
    }

    /// Whether it needs the model with this id loaded.
    fn uses(&self, model: &str) -> bool {
        self.model.id == model || self.looker.is_some_and(|l| l.id == model)
    }

    /// The word list it needs ready, and the model to read it with.
    fn needed_words(&self) -> Option<(&'static ModelChoice, Words<'_>)> {
        match &self.work {
            Work::MatchWords(list, _) => Some((self.model, list.words())),
            _ => Some((self.looker?, Words::Own(second_look::prompts()))),
        }
    }

    /// The Local program tagger `t`, which runs no model.
    pub fn program(t: &Tagger) -> Option<Self> {
        if t.method != Method::LocalProgram {
            return None;
        }
        Self::of(t, &local::MODEL)
    }

    /// True for a Local program, which needs no model runtime.
    pub fn is_program(&self) -> bool {
        matches!(self.work, Work::Program(..))
    }

    /// Its (tagger, model, options hash) key in the album.
    fn key(&self) -> store::Key<'_> {
        (self.id.as_str(), self.model.id, self.options_hash.as_str())
    }
}

/// A tagger whose model takes this long a photo, or longer, is slow.
const SLOW_SECONDS: f32 = 1.0;

/// Which step of the work a tagger is in, in the order they run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Pass {
    /// A moment a photo.
    Fast,
    /// Seconds a photo, or not known (a Local program).
    Slow,
    /// Its word list must be made ready first, which can take most of an
    /// hour; then it is fast.
    List,
}

impl Pass {
    fn of(a: &Active, list_ready: bool) -> Self {
        match &a.work {
            Work::MatchWords(List::Species, _) if !list_ready => Pass::List,
            Work::Describe | Work::Program(..) => Pass::Slow,
            Work::Classify(s) if s.closer => Pass::Slow,
            Work::MatchWords(..) | Work::Classify(_) | Work::Detect(_)
                if a.model.seconds_per_photo >= SLOW_SECONDS =>
            {
                Pass::Slow
            }
            Work::MatchWords(..) | Work::Classify(_) | Work::Detect(_) => Pass::Fast,
        }
    }
}

/// One step of the queue: its taggers and the photos they still need.
struct Step {
    pass: Pass,
    /// Tagger ids.
    taggers: Vec<String>,
    ids: BTreeSet<i64>,
}

/// The photo to tag next, and the index of its step: the selected photo
/// (the first of the focus list) gets every job that can run now; then the
/// steps in turn, each with the photos on screen first. None when only
/// steps that wait for a word list are left.
fn next_photo(steps: &[Step], focus: &VecDeque<i64>) -> Option<(usize, i64)> {
    let runs = || {
        steps
            .iter()
            .enumerate()
            .filter(|(_, s)| s.pass != Pass::List && !s.ids.is_empty())
    };
    if let Some(&f) = focus.front()
        && let Some((n, _)) = runs().find(|(_, s)| s.ids.contains(&f))
    {
        return Some((n, f));
    }
    let (n, step) = runs().next()?;
    let on_screen = focus.iter().find(|f| step.ids.contains(f));
    Some((n, *on_screen.or(step.ids.first())?))
}

/// The keys of a list.
fn keys(active: &[Active]) -> Vec<store::Key<'_>> {
    active.iter().map(Active::key).collect()
}

/// Stamps each row with the options hash of the tagger that made it.
fn stamp(rows: &mut [TagRow], taggers: &[Active]) {
    for r in rows {
        r.options_hash = taggers
            .iter()
            .find(|t| t.id == r.tagger && t.model.id == r.model_id)
            .map(|t| t.options_hash.clone());
    }
}

/// What reading a photo's picture gave.
pub enum Picture {
    /// The medium thumbnail, and the file name.
    Ready(RgbImage, String),
    /// The thumbnail could not be made or decoded.
    Unreadable(String),
    /// The file is no longer there: skip it.
    Gone,
}

/// Where the tagging thread gets pictures.
pub trait Pictures: Send + Sync {
    fn picture(&self, id: i64) -> Picture;

    /// The photo's file, for a Local program's `{path}`; None when it is
    /// not known.
    fn path(&self, _id: i64) -> Option<PathBuf> {
        None
    }
}

/// The open album, as the tagging thread sees it.
#[derive(Clone)]
pub struct AlbumWork {
    pub album: Arc<Album>,
    pub pictures: Arc<dyn Pictures>,
    /// True while a full scan runs; tagging waits for it.
    pub scanning: Arc<dyn Fn() -> bool + Send + Sync>,
}

/// The answer to a Regenerate, taken by whoever answers first: the tagging
/// thread, or the watchdog when it writes the thread off.
type Reply = Arc<Mutex<Option<mpsc::Sender<AppResult<()>>>>>;

fn answer(reply: &Reply, result: AppResult<()>) {
    if let Some(tx) = reply.lock().unwrap_or_else(|p| p.into_inner()).take() {
        let _ = tx.send(result);
    }
}

fn stopped() -> AppError {
    AppError::new(ErrorCode::TaggingStopped, words::TAGGING_STOPPED)
}

/// A Regenerate waiting for the tagging thread.
struct Job {
    id: i64,
    active: Option<Active>,
    full: bool,
    /// The describe tagger (id, name); none for a load only.
    tagger: Option<(String, String)>,
    model: &'static ModelChoice,
    reply: Reply,
    /// Only load the model (for search by meaning's text side); no photo.
    load_only: bool,
}

/// What the tagging thread is running now, for the watchdog.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RunKind {
    Load,
    Photo,
    Regenerate,
}

#[derive(Clone)]
struct InRun {
    epoch: u64,
    generation: u64,
    kind: RunKind,
    id: i64,
    /// The tagger of a photo run: id and name.
    tagger: Option<(String, String)>,
    model: &'static ModelChoice,
    /// When the run was asked to end: its deadline, or earlier when it was
    /// told to stop.
    ends: Instant,
    reply: Option<Reply>,
}

/// The run in hand is told to end now (the album closed, Owlbum closes).
fn ask_to_end(s: &mut State) {
    let now = Instant::now();
    if let Some(r) = s.in_run.as_mut() {
        r.ends = r.ends.min(now);
    }
}

struct State {
    album: Option<AlbumWork>,
    /// Bumped when the tagging thread is written off; a thread whose epoch
    /// is not this one ends and writes nothing.
    epoch: u64,
    in_run: Option<InRun>,
    jobs: VecDeque<Job>,
    /// Bumped on every album open and close.
    generation: u64,
    /// The active taggers, in the order they run.
    active: Vec<Active>,
    paused: bool,
    /// Start tagging was pressed since the album opened.
    started: bool,
    problem: Option<String>,
    runtime_missing: bool,
    /// Tagger ids.
    not_working: BTreeSet<String>,
    /// Losses in a row, by tagger id.
    losses: HashMap<String, u32>,
    focus: VecDeque<i64>,
    /// The steps and the photos that need work in each; None until built.
    steps: Option<Vec<Step>>,
    /// Something changed since the steps were last started on: what is
    /// being worked out without the lock is already old.
    stale: bool,
    /// Whether a tagger's word list is ready, by tagger id, once known.
    list_ready: HashMap<String, bool>,
    /// How many names of a word list were read and how many it has, by
    /// tagger id: kept while other work gets in between its slices.
    names_read: HashMap<String, (u64, u64)>,
    /// What the page is told of the step at hand.
    step: Option<TaggingStep>,
    counts: Option<(u64, u64, u64)>,
    running: bool,
    /// Set to end the run in hand (album closed).
    stop: Arc<AtomicBool>,
    /// Model ids to unload on the thread at its next turn.
    unload: BTreeSet<&'static str>,
    shutdown: bool,
    /// The scan was running at the last look.
    was_scanning: bool,
    last_sent: Option<TaggingProgress>,
    last_progress_at: Option<Instant>,
    tags_pending: bool,
    last_tags_at: Option<Instant>,
}

impl State {
    /// The steps are worked out again before the next photo.
    fn rebuild(&mut self) {
        self.steps = None;
        self.stale = true;
    }
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    emitter: Arc<dyn Emitter>,
    factory: BackendFactory,
    models: PathBuf,
    threads: usize,
    limits: Limits,
    /// The text side of each loaded model that has one, by model id.
    text: Mutex<Vec<(&'static str, Arc<dyn TextEmbedder>)>>,
    /// Something was asked for since the thread last looked: a slice of a
    /// word list ends at its next batch. Set and cleared under the lock.
    wanted: Arc<AtomicBool>,
    /// The tagging thread now.
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// The tagging thread and its queue.
pub struct Runtime {
    shared: Arc<Shared>,
    /// The watchdog that writes a stuck tagging thread off.
    watch: Mutex<Option<JoinHandle<()>>>,
}

impl Runtime {
    /// A runtime whose thread starts the first time it is needed.
    pub fn new(
        factory: BackendFactory,
        models: PathBuf,
        threads: usize,
        emitter: Arc<dyn Emitter>,
        limits: Limits,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    album: None,
                    epoch: 0,
                    in_run: None,
                    jobs: VecDeque::new(),
                    generation: 0,
                    active: Vec::new(),
                    paused: false,
                    started: false,
                    problem: None,
                    runtime_missing: false,
                    not_working: BTreeSet::new(),
                    losses: HashMap::new(),
                    focus: VecDeque::new(),
                    steps: None,
                    stale: false,
                    list_ready: HashMap::new(),
                    names_read: HashMap::new(),
                    step: None,
                    counts: None,
                    running: false,
                    stop: Arc::new(AtomicBool::new(false)),
                    unload: BTreeSet::new(),
                    shutdown: false,
                    was_scanning: false,
                    last_sent: None,
                    last_progress_at: None,
                    tags_pending: false,
                    last_tags_at: None,
                }),
                wake: Condvar::new(),
                emitter,
                factory,
                models,
                threads,
                limits,
                text: Mutex::new(Vec::new()),
                wanted: Arc::new(AtomicBool::new(false)),
                thread: Mutex::new(None),
            }),
            watch: Mutex::new(None),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared.lock()
    }

    fn ensure_thread(&self) {
        if self.shared.lock().shutdown {
            return;
        }
        let none = self
            .shared
            .thread
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_none();
        if none {
            spawn_worker(&self.shared);
        }
        let mut w = self.watch.lock().unwrap_or_else(|p| p.into_inner());
        if w.is_none() {
            let shared = Arc::clone(&self.shared);
            *w = std::thread::Builder::new()
                .name("owlbum-tagging-watch".into())
                .spawn(move || watch(&shared))
                .ok();
        }
    }

    /// Changes something and wakes the thread; sends the status at once.
    fn change(&self, f: impl FnOnce(&mut State)) {
        {
            let mut s = self.state();
            f(&mut s);
            self.shared.wanted.store(true, Ordering::Relaxed);
        }
        self.ensure_thread();
        self.shared.wake.notify_all();
        self.shared.publish(true);
    }

    /// The open album, or none. Clears the pause, Start tagging, the focus
    /// list and the problem; the run in hand is told to end and its result
    /// is dropped.
    pub fn attach(&self, album: Option<AlbumWork>) {
        let jobs = {
            let mut s = self.state();
            std::mem::take(&mut s.jobs)
        };
        for job in jobs {
            answer(&job.reply, Err(stopped()));
        }
        self.change(|s| {
            s.stop.store(true, Ordering::Relaxed);
            ask_to_end(s);
            s.stop = Arc::new(AtomicBool::new(false));
            s.generation += 1;
            s.album = album;
            s.paused = false;
            s.started = false;
            s.problem = None;
            s.runtime_missing = false;
            s.focus.clear();
            s.step = None;
            s.rebuild();
            s.counts = None;
            s.tags_pending = false;
        });
    }

    /// The taggers that run. A model no active tagger uses any more is
    /// unloaded; when the list changed, the queue and counts are built
    /// again.
    pub fn set_active(&self, active: Vec<Active>) {
        self.change(|s| {
            if s.active == active {
                return;
            }
            for old in &s.active {
                for model in std::iter::once(old.model).chain(old.looker) {
                    if !active.iter().any(|a| a.uses(model.id)) {
                        s.unload.insert(model.id);
                    }
                }
            }
            s.not_working
                .retain(|id| active.iter().any(|a| &a.id == id));
            s.active = active;
            s.rebuild();
            s.list_ready.clear();
            s.names_read.clear();
            s.step = None;
            s.counts = None;
        });
    }

    /// Clears the not-working set and the loss counts (a changed list, a
    /// finished download, a removed model); the queue is built again, so
    /// taggers that stopped pick their photos up.
    pub fn clear_not_working(&self) {
        self.change(|s| {
            s.not_working.clear();
            s.losses.clear();
            // A model came or went, and its word lists with it.
            s.list_ready.clear();
            s.names_read.clear();
            s.rebuild();
        });
    }

    /// Unloads a model now, if it is loaded (a removed model).
    pub fn unload(&self, model: &'static str) {
        self.change(|s| {
            s.unload.insert(model);
        });
    }

    /// `tagging_pause`.
    pub fn pause(&self, paused: bool) {
        self.change(|s| s.paused = paused);
    }

    /// `tagging_start` (Start tagging): the queue tags the open album from
    /// now until it closes, and the pause is cleared. Nothing is tagged
    /// before this is called for an album (#299).
    pub fn start(&self) {
        self.change(|s| {
            s.started = true;
            s.paused = false;
        });
    }

    /// `tagging_restart`: clears the problem, the not-working set and the
    /// loss counts, then starts the queue.
    pub fn restart(&self) {
        self.change(|s| {
            s.problem = None;
            s.runtime_missing = false;
            s.not_working.clear();
            s.losses.clear();
            s.rebuild();
        });
    }

    /// `tagging_focus`: the selected photo, then the photos on screen.
    pub fn focus(&self, ids: &[i64]) {
        let mut s = self.state();
        s.focus = ids.iter().copied().take(MAX_FOCUS).collect();
        drop(s);
        self.shared.wake.notify_all();
    }

    /// The album's rows changed (a scan, the watcher): the list and the
    /// counts are read again.
    pub fn album_changed(&self) {
        {
            let mut s = self.state();
            s.rebuild();
            s.counts = None;
            self.shared.wanted.store(true, Ordering::Relaxed);
        }
        self.ensure_thread();
        self.shared.wake.notify_all();
    }

    /// `tagging_retry_failed`: deletes the failed rows of the active
    /// taggers for the eligible photos and their copies. Answers how many
    /// photos were cleared.
    pub fn retry_failed(&self) -> crate::error::AppResult<u64> {
        let (album, active) = {
            let s = self.state();
            (s.album.clone(), s.active.clone())
        };
        let Some(work) = album else {
            return Ok(0);
        };
        let scope = work.album.location().scope.clone();
        let cleared = work
            .album
            .db()
            .write(move |tx| store::retry_failed(tx, &keys(&active), &scope))?;
        self.change(|s| {
            s.rebuild();
            s.counts = None;
            s.tags_pending = true;
            s.last_tags_at = None;
        });
        self.shared.flush_tags(true);
        Ok(cleared)
    }

    /// The open album's work, for "Test on this photo".
    pub fn album_work(&self) -> Option<AlbumWork> {
        self.state().album.clone()
    }

    /// The status, as the event carries it. Reading it changes nothing.
    pub fn status(&self) -> TaggingProgress {
        self.shared.progress(&self.state())
    }

    /// The text side of a loaded model.
    pub fn text_embedder(&self, model: &str) -> Option<Arc<dyn TextEmbedder>> {
        self.shared
            .text
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|(id, _)| *id == model)
            .map(|(_, t)| Arc::clone(t))
    }

    /// The active taggers that work: chosen, installed, not paused, and
    /// not in the not-working set. In list order.
    pub fn active(&self) -> Vec<Active> {
        let s = self.state();
        s.active
            .iter()
            .filter(|a| !s.not_working.contains(&a.id))
            .cloned()
            .collect()
    }

    /// Regenerate (docs/07-tagging.md, "Regenerate"): a new sampled
    /// caption for one photo from a describe tagger, run on the tagging
    /// thread after the photo in hand and before the next one, even while
    /// paused. Returns when the new sentence is written, or with the error.
    pub fn regenerate(&self, id: i64, tagger: &Active) -> AppResult<()> {
        self.regenerate_with(id, tagger, false)
    }

    pub fn regenerate_with(&self, id: i64, tagger: &Active, full: bool) -> AppResult<()> {
        let (tx, rx) = mpsc::channel();
        let reply: Reply = Arc::new(Mutex::new(Some(tx)));
        self.change(|s| {
            s.jobs.push_back(Job {
                id,
                active: Some(tagger.clone()),
                full,
                tagger: Some((tagger.id.clone(), tagger.name.clone())),
                model: tagger.model,
                reply: Arc::clone(&reply),
                load_only: false,
            });
        });
        if self.state().shutdown {
            answer(&reply, Err(stopped()));
        }
        rx.recv().unwrap_or_else(|_| Err(stopped()))
    }

    /// Search by meaning's text side for `model`, loading the model on the
    /// tagging thread when it is not loaded (it unloads after five idle
    /// minutes). The load waits behind the run in hand, and at most
    /// `limit`; None when the model will not load in time.
    pub fn text_for(
        &self,
        model: &'static ModelChoice,
        limit: Duration,
    ) -> Option<Arc<dyn TextEmbedder>> {
        let loaded = || self.text_embedder(model.id);
        if let Some(t) = loaded() {
            return Some(t);
        }
        let (tx, rx) = mpsc::channel();
        let reply: Reply = Arc::new(Mutex::new(Some(tx)));
        self.change(|s| {
            s.jobs.push_back(Job {
                id: 0,
                active: None,
                full: false,
                tagger: None,
                model,
                reply: Arc::clone(&reply),
                load_only: true,
            });
        });
        if self.state().shutdown {
            answer(&reply, Err(stopped()));
        }
        match rx.recv_timeout(limit) {
            Ok(Ok(())) => loaded(),
            _ => None,
        }
    }

    /// Stops the thread and unloads the models (Owlbum closes). Waits for
    /// the run in hand to end, at most `stuck`; a thread still running
    /// then is left behind.
    pub fn shutdown(&self) {
        let jobs = {
            let mut s = self.state();
            s.shutdown = true;
            s.stop.store(true, Ordering::Relaxed);
            ask_to_end(&mut s);
            std::mem::take(&mut s.jobs)
        };
        for job in jobs {
            answer(&job.reply, Err(stopped()));
        }
        self.shared.wake.notify_all();
        if let Some(w) = self.watch.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = w.join();
        }
        let thread = self
            .shared
            .thread
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some(t) = thread {
            let start = Instant::now();
            while !t.is_finished() && start.elapsed() < self.shared.limits.stuck {
                std::thread::sleep(Duration::from_millis(5));
            }
            if t.is_finished() {
                let _ = t.join();
            } else {
                tracing::warn!(target: "tagging", "the tagging thread did not end after it was asked to; left behind");
            }
        }
    }
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime")
            .field("status", &self.status())
            .finish()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn progress(&self, s: &State) -> TaggingProgress {
        let any_active = !s.active.is_empty();
        let counted = s.album.as_ref().is_some_and(|a| !a.album.is_view_only()) && any_active;
        let (total, done, failed) = if counted {
            s.counts.unwrap_or_default()
        } else {
            (0, 0, 0)
        };
        TaggingProgress {
            total,
            done,
            failed,
            paused: s.paused,
            started: s.started,
            running: s.running,
            not_working: s
                .active
                .iter()
                .filter(|a| s.not_working.contains(&a.id))
                .map(|a| a.id.clone())
                .collect(),
            problem: s.problem.clone(),
            // Without a problem, only while a model tagger is still listed:
            // a list of Local programs needs no runtime.
            runtime_missing: s.runtime_missing
                && (s.problem.is_some() || s.active.iter().any(|a| !a.is_program())),
            // Not while a scan or a problem holds the queue.
            step: s
                .step
                .clone()
                .filter(|_| counted && (s.running || s.paused)),
        }
    }

    /// Sends `tagging_progress` when it changed: at once for a change of
    /// state, at most every `progress_event` when only the counts moved.
    fn publish(&self, force_counts: bool) {
        let mut s = self.lock();
        let now = self.progress(&s);
        if s.last_sent.as_ref() == Some(&now) {
            return;
        }
        let state_changed = s.last_sent.as_ref().is_none_or(|l| {
            l.paused != now.paused
                || l.started != now.started
                || l.running != now.running
                || l.not_working != now.not_working
                || l.problem != now.problem
                || l.runtime_missing != now.runtime_missing
                || step_id(&l.step) != step_id(&now.step)
        });
        let due = s
            .last_progress_at
            .is_none_or(|t| t.elapsed() >= self.limits.progress_event);
        if state_changed || force_counts || due {
            s.last_sent = Some(now.clone());
            s.last_progress_at = Some(Instant::now());
            drop(s);
            emit(&*self.emitter, &now);
        }
    }

    /// Sends `album_changed { reason: "tags" }` when one is waiting and it
    /// is due (or `now`).
    fn flush_tags(&self, now: bool) {
        let album = {
            let mut s = self.lock();
            if !s.tags_pending {
                return;
            }
            let due = s
                .last_tags_at
                .is_none_or(|t| t.elapsed() >= self.limits.tags_event);
            if !(now || due) {
                return;
            }
            s.tags_pending = false;
            s.last_tags_at = Some(Instant::now());
            s.album.as_ref().map(|a| Arc::clone(&a.album))
        };
        if let Some(album) = album {
            emit(
                &*self.emitter,
                &AlbumChanged {
                    revision: album.next_revision(),
                    reason: ChangeReason::Tags,
                    rekeyed: Vec::new(),
                },
            );
        }
    }

    fn set_text(&self, backend: &dyn TagBackend) {
        let text: Vec<(&'static str, Arc<dyn TextEmbedder>)> = backend
            .loaded()
            .into_iter()
            .filter_map(|id| backend.text_embedder(id).map(|t| (id, t)))
            .collect();
        *self.text.lock().unwrap_or_else(|p| p.into_inner()) = text;
    }

    /// Every active tagger that runs `model` stops working (its model
    /// would not load).
    fn model_not_working(s: &mut State, model: &str) {
        let ids: Vec<String> = s
            .active
            .iter()
            .filter(|a| a.uses(model))
            .map(|a| a.id.clone())
            .collect();
        s.not_working.extend(ids);
    }
}

/// Starts a tagging thread for the current epoch.
fn spawn_worker(shared: &Arc<Shared>) {
    let epoch = shared.lock().epoch;
    let for_thread = Arc::clone(shared);
    let handle = std::thread::Builder::new()
        .name("owlbum-tagging".into())
        .spawn(move || run(&for_thread, epoch))
        .ok();
    *shared.thread.lock().unwrap_or_else(|p| p.into_inner()) = handle;
}

/// The watchdog ("Timeouts", step 3): a run that has not returned `stuck`
/// after it was asked to end writes its thread off. A new thread starts
/// with empty slots; the old one's result is ignored when it returns.
fn watch(shared: &Arc<Shared>) {
    let tick = (shared.limits.stuck / 4).clamp(Duration::from_millis(5), Duration::from_secs(1));
    loop {
        let mut s = shared.lock();
        if s.shutdown {
            return;
        }
        let late = s
            .in_run
            .as_ref()
            .is_some_and(|r| r.epoch == s.epoch && Instant::now() >= r.ends + shared.limits.stuck);
        if !late {
            let _ = shared.wake.wait_timeout(s, tick);
            continue;
        }
        let Some(r) = s.in_run.take() else { continue };
        s.epoch += 1;
        tracing::warn!(target: "tagging", "{} did not end {:?} after it was asked to; the tagging thread is written off", r.model.id, shared.limits.stuck);
        let mut write = None;
        match (r.kind, &r.tagger) {
            (RunKind::Load, _) => Shared::model_not_working(&mut s, r.model.id),
            (RunKind::Photo, Some((tagger, _))) => {
                let n = s.losses.entry(tagger.clone()).or_insert(0);
                *n += 1;
                if *n >= MAX_LOSSES {
                    s.not_working.insert(tagger.clone());
                }
                if s.generation == r.generation {
                    write = s.album.clone();
                }
            }
            _ => {}
        }
        s.counts = None;
        s.running = false;
        drop(s);
        if let Some(reply) = &r.reply {
            answer(
                reply,
                Err(AppError::new(
                    ErrorCode::TaggingTimeout,
                    words::tagging_timeout(r.model.label),
                )),
            );
        }
        if let (Some(work), Some((tagger, name))) = (write, &r.tagger) {
            // As a timeout: a failed row for the photo.
            let mut row = TagRow::failed(
                tagger,
                name,
                r.model.id,
                words::TOOK_TOO_LONG,
                store::now_ms(),
            );
            stamp(std::slice::from_mut(&mut row), &shared.lock().active);
            let id = r.id;
            if let Ok(ids) = work
                .album
                .db()
                .write(move |tx| store::write(tx, id, &[row]))
            {
                work.album.sidecars().mark(ids.iter().copied());
                work.album.vectors().stale(ids);
            }
            let mut s = shared.lock();
            s.tags_pending = true;
        }
        shared
            .text
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        spawn_worker(shared);
        shared.wake.notify_all();
        shared.publish(true);
    }
}

/// Marks what the thread runs now, for the watchdog.
#[allow(clippy::too_many_arguments)]
fn running(
    shared: &Shared,
    epoch: u64,
    generation: u64,
    kind: RunKind,
    id: i64,
    tagger: Option<&Active>,
    model: &'static ModelChoice,
    limit: Duration,
    reply: Option<&Reply>,
) {
    let mut s = shared.lock();
    if s.epoch == epoch {
        s.in_run = Some(InRun {
            epoch,
            generation,
            kind,
            id,
            tagger: tagger.map(|a| (a.id.clone(), a.name.clone())),
            model,
            ends: Instant::now() + limit,
            reply: reply.cloned(),
        });
        if s.stop.load(Ordering::Relaxed) || s.shutdown {
            ask_to_end(&mut s);
        }
    }
}

/// The run in hand returned. False when this thread was written off
/// meanwhile: it must stop and write nothing.
fn returned(shared: &Shared, epoch: u64) -> bool {
    let mut s = shared.lock();
    if s.epoch != epoch {
        return false;
    }
    s.in_run = None;
    true
}

/// What tells one step from another, whatever its counts.
fn step_id(s: &Option<TaggingStep>) -> Option<(u32, u32, bool)> {
    s.as_ref().map(|s| (s.number, s.of, s.preparing))
}

/// What the thread does next.
enum Next {
    Wait(Option<Duration>),
    Regenerate {
        work: AlbumWork,
        job: Job,
        generation: u64,
        stop: Arc<AtomicBool>,
    },
    Tag {
        work: AlbumWork,
        id: i64,
        taggers: Vec<Active>,
        generation: u64,
        stop: Arc<AtomicBool>,
        first_of_focus: bool,
    },
    /// Make a tagger's word list ready, a slice at a time.
    Prepare {
        tagger: Active,
        generation: u64,
    },
    Exit,
}

/// The tagging thread.
fn run(shared: &Arc<Shared>, epoch: u64) {
    let mut backend: Option<Box<dyn TagBackend>> = None;
    let mut last_work = Instant::now();
    loop {
        if shared.lock().epoch != epoch {
            // Written off by the watchdog: a new thread has taken over.
            return;
        }
        // Unloads asked for.
        let unload: Vec<&'static str> = std::mem::take(&mut shared.lock().unload)
            .into_iter()
            .collect();
        if let Some(b) = backend.as_mut() {
            for model in unload {
                b.unload(model);
            }
            shared.set_text(&**b);
        }
        let next = pick(shared);
        // The model runtime starts only when a model is needed: a list of
        // Local programs runs without it.
        let needs_models = match &next {
            Next::Tag { taggers, .. } => taggers.iter().any(|t| !t.is_program()),
            Next::Regenerate { job, .. } => job.active.as_ref().is_none_or(|t| !t.is_program()),
            Next::Prepare { .. } => true,
            _ => false,
        };
        if needs_models && backend.is_none() {
            match (shared.factory)() {
                Ok(b) => {
                    backend = Some(b);
                    // A library put in place by hand is found here too.
                    shared.lock().runtime_missing = false;
                }
                Err(e) => {
                    let mut s = shared.lock();
                    let ids: Vec<String> = s
                        .active
                        .iter()
                        .filter(|a| !a.is_program())
                        .map(|a| a.id.clone())
                        .collect();
                    s.not_working.extend(ids);
                    // With Local programs in the list the queue goes on for
                    // them, so there is no `problem`; a missing library is
                    // still offered for download (#298).
                    if s.active.iter().all(|a| !a.is_program()) {
                        s.problem = Some(words::runtime_failed(&e.reason));
                    }
                    s.runtime_missing = e.missing;
                    // The photo picked goes back: the Local programs tag it.
                    s.rebuild();
                    drop(s);
                    if let Next::Regenerate { job, .. } = &next {
                        answer(
                            &job.reply,
                            Err(AppError::new(
                                ErrorCode::ModelLoadFailed,
                                words::model_load_failed(job.model.label),
                            )),
                        );
                    }
                    shared.publish(true);
                    continue;
                }
            }
        }
        match next {
            Next::Exit => {
                if let Some(mut b) = backend.take() {
                    unload_all(&mut *b);
                }
                shared
                    .text
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clear();
                return;
            }
            Next::Wait(limit) => {
                shared.flush_tags(true);
                shared.publish(false);
                let idle = last_work.elapsed();
                if idle >= shared.limits.idle_unload
                    && let Some(b) = backend.as_mut()
                    && !b.loaded().is_empty()
                {
                    unload_all(&mut **b);
                    shared.set_text(&**b);
                }
                let s = shared.lock();
                if s.shutdown {
                    continue;
                }
                let wait = limit.unwrap_or(Duration::from_secs(1)).min(
                    shared
                        .limits
                        .idle_unload
                        .saturating_sub(idle)
                        .max(Duration::from_millis(10)),
                );
                let _ = shared.wake.wait_timeout(s, wait);
            }
            Next::Regenerate {
                work,
                job,
                generation,
                stop,
            } => {
                last_work = Instant::now();
                let result = if job.full
                    || job
                        .active
                        .as_ref()
                        .is_some_and(|t| t.work != Work::Describe)
                {
                    rerun_output(shared, &mut backend, &work, &job, generation, &stop, epoch)
                } else if let Some(b) = backend.as_mut() {
                    if job.load_only {
                        load_text(shared, &mut **b, job.model, (epoch, generation, 0))
                    } else {
                        regenerate(shared, &mut **b, &work, &job, generation, &stop, epoch)
                    }
                } else {
                    Err(stopped())
                };
                if shared.lock().epoch != epoch {
                    return;
                }
                answer(&job.reply, result);
            }
            Next::Prepare { tagger, generation } => {
                last_work = Instant::now();
                let Some(b) = backend.as_mut() else { continue };
                let turn = (epoch, generation, 0);
                let ready = ensure_loaded(shared, &mut **b, tagger.model, turn)
                    && ensure_prepared(shared, &mut **b, &tagger, turn);
                let mut s = shared.lock();
                if s.epoch != epoch {
                    return;
                }
                if ready {
                    // Its photos join the fast step.
                    s.list_ready.insert(tagger.id.clone(), true);
                    s.rebuild();
                }
                drop(s);
                shared.publish(false);
            }
            Next::Tag {
                work,
                id,
                taggers,
                generation,
                stop,
                first_of_focus,
            } => {
                last_work = Instant::now();
                tag(
                    shared,
                    backend.as_deref_mut(),
                    &work,
                    &Turn {
                        id,
                        generation,
                        epoch,
                        stop: &stop,
                        first_of_focus,
                    },
                    &taggers,
                );
            }
        }
    }
}

fn unload_all(b: &mut dyn TagBackend) {
    for model in b.loaded() {
        b.unload(model);
    }
}

/// Chooses the next photo, or how long to wait, and tells the page.
fn pick(shared: &Shared) -> Next {
    let next = choose(shared);
    if matches!(next, Next::Tag { .. } | Next::Prepare { .. }) {
        shared.publish(false);
    }
    next
}

fn choose(shared: &Shared) -> Next {
    let mut s = shared.lock();
    shared.wanted.store(false, Ordering::Relaxed);
    if s.shutdown {
        return Next::Exit;
    }
    let taggers: Vec<Active> = s
        .active
        .iter()
        .filter(|a| !s.not_working.contains(&a.id))
        .cloned()
        .collect();
    let Some(work) = s.album.clone() else {
        s.running = false;
        let jobs = std::mem::take(&mut s.jobs);
        drop(s);
        for job in jobs {
            answer(&job.reply, Err(stopped()));
        }
        return Next::Wait(None);
    };
    // Regenerate comes before the next photo, paused or not.
    if let Some(job) = s.jobs.pop_front() {
        return Next::Regenerate {
            work,
            job,
            generation: s.generation,
            stop: Arc::clone(&s.stop),
        };
    }
    let blocked = work.album.is_view_only() || taggers.is_empty() || s.problem.is_some();
    let scanning = (work.scanning)();
    if std::mem::replace(&mut s.was_scanning, scanning) && !scanning {
        // A scan finished: the list and the counts are read again.
        s.rebuild();
        s.counts = None;
    }
    if s.counts.is_none() && !work.album.is_view_only() {
        // The counts are read when an album opens, a scan finishes or the
        // taggers change.
        let all = s.active.clone();
        let scope = work.album.location().scope.clone();
        drop(s);
        let counts = work
            .album
            .db()
            .read(|c| store::counts(c, &keys(&all), &scope))
            .unwrap_or_default();
        s = shared.lock();
        if s.album
            .as_ref()
            .is_some_and(|a| Arc::ptr_eq(&a.album, &work.album))
        {
            s.counts = Some(counts);
        }
    }
    // Nothing is tagged until the user starts it (#299); the focus list
    // waits for then.
    if blocked || s.paused || !s.started || scanning {
        s.running = false;
        return Next::Wait(Some(Duration::from_millis(500)));
    }
    if s.steps.is_none() {
        let scope = work.album.location().scope.clone();
        let known = s.list_ready.clone();
        s.stale = false;
        drop(s);
        let mut steps: Vec<Step> = Vec::new();
        let mut found = HashMap::new();
        for t in &taggers {
            let ready = known.get(&t.id).copied().unwrap_or_else(|| {
                let dir = install::model_dir(&shared.models, t.model);
                zeroshot::species_ready(t.model.family, &dir)
            });
            found.insert(t.id.clone(), ready);
            let pass = Pass::of(t, ready);
            let ids = work
                .album
                .db()
                .read(|c| store::needs_work(c, t.key(), &scope))
                .unwrap_or_default();
            match steps.iter_mut().find(|s| s.pass == pass) {
                Some(step) => {
                    step.taggers.push(t.id.clone());
                    step.ids.extend(ids);
                }
                None => steps.push(Step {
                    pass,
                    taggers: vec![t.id.clone()],
                    ids: ids.into_iter().collect(),
                }),
            }
        }
        steps.sort_by_key(|s| s.pass);
        s = shared.lock();
        // The album, its photos or the taggers changed meanwhile.
        if s.stale {
            return Next::Wait(Some(Duration::ZERO));
        }
        s.list_ready.extend(found);
        s.steps = Some(steps);
    }
    let s = &mut *s;
    let steps = s.steps.get_or_insert_default();
    // A step whose taggers have all stopped working has nothing to run.
    for step in steps.iter_mut() {
        if !taggers.iter().any(|t| step.taggers.contains(&t.id)) {
            step.ids.clear();
        }
    }
    let of_step = |step: &Step| -> Vec<Active> {
        taggers
            .iter()
            .filter(|t| step.taggers.contains(&t.id))
            .cloned()
            .collect()
    };
    let total = s.counts.map_or(0, |c| c.0);
    let of = steps.len() as u32;
    let told = |n: usize, step: &Step| TaggingStep {
        number: n as u32 + 1,
        of,
        taggers: of_step(step).into_iter().map(|t| t.name).collect(),
        preparing: false,
        done: total.saturating_sub(step.ids.len() as u64),
        total,
    };
    let next = match next_photo(steps, &s.focus) {
        Some((n, id)) => {
            let first_of_focus = s.focus.front() == Some(&id);
            let chosen = of_step(&steps[n]);
            // The bar stays at the step the album is at while the selected
            // photo is taken out of turn.
            s.step = steps
                .iter()
                .enumerate()
                .find(|(_, s)| s.pass != Pass::List && !s.ids.is_empty())
                .filter(|_| of > 1)
                .map(|(n, step)| told(n, step));
            steps[n].ids.remove(&id);
            Next::Tag {
                work,
                id,
                taggers: chosen,
                generation: s.generation,
                stop: Arc::clone(&s.stop),
                first_of_focus,
            }
        }
        None => {
            let waiting = steps
                .iter()
                .enumerate()
                .find(|(_, step)| !step.ids.is_empty())
                .and_then(|(n, step)| Some((n, of_step(step).into_iter().next()?)));
            let Some((n, tagger)) = waiting else {
                s.running = false;
                s.step = None;
                return Next::Wait(None);
            };
            let names = vec![tagger.name.clone()];
            let start = (0, zeroshot::list().len() as u64);
            let (done, total) = s.names_read.get(&tagger.id).copied().unwrap_or(start);
            s.step = Some(TaggingStep {
                number: n as u32 + 1,
                of,
                taggers: names,
                preparing: true,
                done,
                total,
            });
            Next::Prepare {
                tagger,
                generation: s.generation,
            }
        }
    };
    s.running = true;
    next
}

/// Loads `model` if it is not loaded. A failed load verifies the files and
/// puts every tagger that runs it in the not-working set.
fn ensure_loaded(
    shared: &Shared,
    b: &mut dyn TagBackend,
    model: &'static ModelChoice,
    turn: (u64, u64, i64),
) -> bool {
    ensure_loaded_reply(shared, b, model, turn, None)
}

fn ensure_loaded_reply(
    shared: &Shared,
    b: &mut dyn TagBackend,
    model: &'static ModelChoice,
    turn: (u64, u64, i64),
    reply: Option<&Reply>,
) -> bool {
    if b.is_loaded(model.id) {
        return true;
    }
    let (epoch, generation, id) = turn;
    let dir = install::model_dir(&shared.models, model);
    // Word lists are embedded after the load, by `ensure_prepared`.
    let limit = shared.limits.load;
    let stop = Arc::clone(&shared.lock().stop);
    let deadline = Deadline::new(limit, stop);
    running(
        shared,
        epoch,
        generation,
        RunKind::Load,
        id,
        None,
        model,
        limit,
        reply,
    );
    let loaded = match install::quick_state(&dir, model) {
        install::InstallState::Ok => {
            match catch_unwind(AssertUnwindSafe(|| {
                b.load(model, &dir, shared.threads, &deadline)
            })) {
                Ok(r) => r,
                Err(_) => Err(BackendError::Load("the load panicked".into())),
            }
        }
        _ => Err(BackendError::Load(words::incomplete(
            model.label,
            "files missing or unchecked",
        ))),
    };
    if !returned(shared, epoch) {
        return false;
    }
    if loaded.is_err() && deadline.stopped() {
        // Stopped, not broken: the album closed or Owlbum is closing.
        b.unload(model.id);
        return false;
    }
    match loaded {
        Ok(()) => {
            shared.set_text(b);
            true
        }
        Err(e) => {
            b.unload(model.id);
            shared.set_text(b);
            tracing::warn!(target: "tagging", "{} would not load: {e}", model.id);
            // Every present file is hashed again, whatever the marker says.
            let state = install::verify(&dir, model, true);
            tracing::info!(target: "tagging", "{} after the failed load: {state:?}", model.id);
            Shared::model_not_working(&mut shared.lock(), model.id);
            shared.publish(true);
            false
        }
    }
}

/// Makes a tagger's word list ready on its loaded model: a Match words
/// tagger's, or the second look's, whose CLIP model is loaded here too
/// (issue 290): embeds it, or reads its cache. The first time this can be
/// long (31,344 species names), so it has the species list's limit and
/// shows as loading; closing the album stops it without blame, and it goes
/// on from where it stopped next time. A list that cannot be made ready
/// puts the tagger in the not-working set. False when the tagger cannot
/// run now.
fn ensure_prepared(
    shared: &Shared,
    b: &mut dyn TagBackend,
    t: &Active,
    turn: (u64, u64, i64),
) -> bool {
    ensure_prepared_reply(shared, b, t, turn, None)
}

fn ensure_prepared_reply(
    shared: &Shared,
    b: &mut dyn TagBackend,
    t: &Active,
    turn: (u64, u64, i64),
    reply: Option<&Reply>,
) -> bool {
    let Some((model, words)) = t.needed_words() else {
        return true;
    };
    if let Some(looker) = t.looker
        && !ensure_loaded_reply(shared, b, looker, turn, reply)
    {
        return false;
    }
    if b.prepared(model.id, &words) {
        return true;
    }
    let (epoch, generation, id) = turn;
    let limit = shared.limits.species_list;
    let stop = Arc::clone(&shared.lock().stop);
    let mut deadline = Deadline::new(limit, stop);
    // The other lists are short, and are read before the photo in hand.
    if words == Words::Species {
        deadline = deadline.pausing(shared.limits.list_slice, Arc::clone(&shared.wanted));
    }
    running(
        shared,
        epoch,
        generation,
        RunKind::Load,
        id,
        None,
        model,
        limit,
        reply,
    );
    let prepared = catch_unwind(AssertUnwindSafe(|| b.prepare(model.id, &words, &deadline)))
        .unwrap_or_else(|_| Err(BackendError::Load("preparing the list panicked".into())));
    if !returned(shared, epoch) {
        return false;
    }
    match prepared {
        Ok(()) => true,
        // Stopped, not broken: the album closed or Owlbum is closing.
        Err(_) if deadline.stopped() => false,
        // The slice is over: the queue looks round and comes back to it.
        Err(BackendError::NotYet { done, total }) => {
            let mut s = shared.lock();
            if s.list_ready.insert(t.id.clone(), false) != Some(false) {
                // Its cache turned out not to be usable.
                s.rebuild();
            }
            s.names_read
                .insert(t.id.clone(), (done as u64, total as u64));
            false
        }
        Err(e) => {
            tracing::warn!(target: "tagging", "{}: its word list on {} could not be made ready: {e}", t.name, model.id);
            shared.lock().not_working.insert(t.id.clone());
            shared.publish(true);
            false
        }
    }
}

/// One photo's turn on the tagging thread.
struct Turn<'a> {
    id: i64,
    generation: u64,
    /// The thread's epoch: a thread written off writes nothing.
    epoch: u64,
    stop: &'a Arc<AtomicBool>,
    first_of_focus: bool,
}

/// The photo's file key now; None when it cannot be read.
fn file_key(album: &Album, id: i64) -> Option<String> {
    album.db().read(|c| store::file_key(c, id)).ok().flatten()
}

/// Tags one photo with the active taggers.
fn tag(
    shared: &Shared,
    mut b: Option<&mut (dyn TagBackend + 'static)>,
    work: &AlbumWork,
    turn: &Turn<'_>,
    taggers: &[Active],
) {
    let Turn {
        id,
        generation,
        epoch,
        stop,
        first_of_focus,
    } = *turn;
    let album = &work.album;
    let scope = album.location().scope.clone();
    let current = || {
        let s = shared.lock();
        s.generation == generation && s.epoch == epoch && !stop.load(Ordering::Relaxed)
    };
    // Copies' rows first: no model runs for them.
    let owned: Vec<(String, &'static str, String)> = taggers
        .iter()
        .map(|t| (t.id.clone(), t.model.id, t.options_hash.clone()))
        .collect();
    if album
        .db()
        .write(move |tx| {
            let active: Vec<store::Key<'_>> = owned
                .iter()
                .map(|(t, m, h)| (t.as_str(), *m, h.as_str()))
                .collect();
            store::take_from_copies(tx, id, &active)
        })
        .is_ok_and(|taken| {
            album.sidecars().mark([id]);
            !taken.is_empty()
        })
    {
        album.vectors().stale([id]);
    }
    let mut todo = Vec::new();
    for t in taggers {
        let has = album
            .db()
            .read(|c| store::has_current(c, id, &t.id, t.model.id, Some(&t.options_hash)))
            .unwrap_or(false);
        if !has {
            todo.push(t);
        }
    }
    let touched_before = album
        .db()
        .read(|c| {
            let mut ids = vec![id];
            ids.extend(store::copies(c, id)?);
            Ok(ids)
        })
        .unwrap_or_else(|_| vec![id]);
    let all = shared.lock().active.clone();
    let before = states(album, &touched_before, &keys(&all), &scope);
    let mut rows = Vec::new();
    let seen = file_key(album, id);
    if !todo.is_empty() {
        let picture = work.pictures.picture(id);
        let (rgb, name) = match picture {
            Picture::Gone => return,
            Picture::Ready(rgb, name) => (Some(rgb), name),
            Picture::Unreadable(name) => (None, name),
        };
        for t in todo {
            if !current() {
                return;
            }
            let m = t.model;
            let made_at = store::now_ms();
            let Some(rgb) = rgb.as_ref() else {
                rows.push(TagRow::failed(
                    &t.id,
                    &t.name,
                    m.id,
                    words::COULD_NOT_READ_PHOTO,
                    made_at,
                ));
                continue;
            };
            if shared.lock().not_working.contains(&t.id) {
                continue;
            }
            if let Work::Program(program, limit, scoring) = &t.work {
                let path = work.pictures.path(id);
                let title = crate::info::travel::title_of(&work.album, id).unwrap_or_default();
                let input = local::Input {
                    rgb,
                    path: path.as_deref(),
                    name: &name,
                    title: &title,
                };
                let deadline = Deadline::new(*limit, Arc::clone(stop));
                running(
                    shared,
                    epoch,
                    generation,
                    RunKind::Photo,
                    id,
                    Some(t),
                    m,
                    *limit,
                    None,
                );
                let outcome = local::run(program, &input, &deadline, scoring);
                if !returned(shared, epoch) || !current() {
                    return;
                }
                match outcome {
                    Ok(reply) => {
                        shared.lock().losses.remove(&t.id);
                        rows.push(program_row(t, reply, made_at));
                    }
                    Err(local::Failure::Stopped) => return,
                    Err(f) => {
                        // Every failure of a program counts towards the
                        // three losses: a program that is missing or
                        // broken stops after three photos.
                        let message = match f {
                            local::Failure::Failed(m) => m,
                            _ => words::PROGRAM_TIMEOUT.to_owned(),
                        };
                        rows.push(TagRow::failed(&t.id, &t.name, m.id, &message, made_at));
                        loss(shared, None, t);
                    }
                }
                continue;
            }
            let Some(b) = b.as_deref_mut() else {
                continue;
            };
            if shared.lock().not_working.contains(&t.id)
                || !ensure_loaded(shared, b, m, (epoch, generation, id))
                || !ensure_prepared(shared, b, t, (epoch, generation, id))
            {
                if !current() {
                    return;
                }
                continue;
            }
            let image = TagImage { rgb, name: &name };
            let limit = match t.work {
                Work::Describe => shared.limits.describe,
                Work::Detect(_) => shared.limits.keywords,
                Work::MatchWords(..) => shared.limits.keywords,
                // Look closer runs the model on up to about 30 parts.
                Work::Classify(s) if s.closer => shared.limits.species * CLOSER_RUNS,
                Work::Classify(_) => shared.limits.species,
                Work::Program(_, limit, _) => limit,
            };
            let deadline = Deadline::new(limit, Arc::clone(stop));
            running(
                shared,
                epoch,
                generation,
                RunKind::Photo,
                id,
                Some(t),
                m,
                limit,
                None,
            );
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                run_tagger(b, t, &image, &deadline, made_at)
            }));
            if !returned(shared, epoch) || !current() {
                return;
            }
            match outcome {
                Ok(Ok(row)) => {
                    shared.lock().losses.remove(&t.id);
                    rows.push(row);
                }
                Ok(Err(BackendError::Photo(msg))) => {
                    shared.lock().losses.remove(&t.id);
                    rows.push(TagRow::failed(&t.id, &t.name, m.id, &msg, made_at));
                }
                Ok(Err(BackendError::Timeout)) => {
                    rows.push(TagRow::failed(
                        &t.id,
                        &t.name,
                        m.id,
                        words::TOOK_TOO_LONG,
                        made_at,
                    ));
                    loss(shared, Some(b), t);
                }
                Ok(Err(
                    BackendError::Lost(_) | BackendError::Load(_) | BackendError::NotYet { .. },
                ))
                | Err(_) => {
                    loss(shared, Some(b), t);
                    // No row: the photo is tried again.
                    let mut s = shared.lock();
                    for step in s.steps.iter_mut().flatten() {
                        if step.taggers.contains(&t.id) {
                            step.ids.insert(id);
                        }
                    }
                    // Not at once, when it was the selected photo.
                    s.focus.retain(|f| *f != id);
                }
            }
        }
    }
    if !current() {
        return;
    }
    if !rows.is_empty() {
        stamp(&mut rows, taggers);
        let written = album.db().write(move |tx| {
            // An edit saved into the file while the models ran moved the
            // pixels, so the boxes are of a picture that is gone.
            if store::file_key(tx, id)? != seen {
                for row in &mut rows {
                    row.found.clear();
                }
            }
            store::write(tx, id, &rows)
        });
        if let Ok(ids) = &written {
            album.sidecars().mark(ids.iter().copied());
            album.vectors().stale(ids.iter().copied());
        }
        if let Err(e) = written {
            let mut s = shared.lock();
            s.problem = Some(e.message);
            drop(s);
            shared.publish(true);
            return;
        }
    }
    let after = states(album, &touched_before, &keys(&all), &scope);
    {
        let mut s = shared.lock();
        if s.generation != generation {
            return;
        }
        if let Some((_, done, failed)) = s.counts.as_mut() {
            for (b4, af) in before.iter().zip(&after) {
                let (Some(b4), Some(af)) = (b4, af) else {
                    continue;
                };
                *done = (*done + u64::from(af.0)).saturating_sub(u64::from(b4.0));
                *failed = (*failed + u64::from(af.1)).saturating_sub(u64::from(b4.1));
            }
        }
        s.tags_pending = true;
    }
    shared.publish(false);
    shared.flush_tags(first_of_focus);
}

/// A full, explicit run bypasses the stored-result shortcut. Failures leave
/// the previous row untouched; success replaces only this tagger's output.
fn rerun_output(
    shared: &Shared,
    backend: &mut Option<Box<dyn TagBackend>>,
    work: &AlbumWork,
    job: &Job,
    generation: u64,
    stop: &Arc<AtomicBool>,
    epoch: u64,
) -> AppResult<()> {
    let t = job.active.as_ref().ok_or_else(stopped)?;
    let id = job.id;
    let m = t.model;
    let current = || {
        let s = shared.lock();
        s.generation == generation && s.epoch == epoch && !stop.load(Ordering::Relaxed)
    };
    let seen = file_key(&work.album, id);
    let (rgb, name) = match work.pictures.picture(id) {
        Picture::Ready(rgb, name) => (rgb, name),
        Picture::Gone => {
            return Err(AppError::new(
                ErrorCode::PhotoNotFound,
                crate::text::photo::NOT_FOUND,
            ));
        }
        Picture::Unreadable(_) => return Err(AppError::internal(words::COULD_NOT_READ_PHOTO)),
    };
    let made_at = store::now_ms();
    let mut row = if let Work::Program(program, limit, scoring) = &t.work {
        let path = work.pictures.path(id);
        let title = crate::info::travel::title_of(&work.album, id).unwrap_or_default();
        let input = local::Input {
            rgb: &rgb,
            path: path.as_deref(),
            name: &name,
            title: &title,
        };
        let deadline = Deadline::new(*limit, Arc::clone(stop));
        running(
            shared,
            epoch,
            generation,
            RunKind::Regenerate,
            id,
            Some(t),
            m,
            *limit,
            Some(&job.reply),
        );
        let result = local::run(program, &input, &deadline, scoring);
        if !returned(shared, epoch) || !current() {
            return Err(stopped());
        }
        let reply = result.map_err(|e| match e {
            local::Failure::Stopped => stopped(),
            local::Failure::Timeout => {
                AppError::new(ErrorCode::TaggingTimeout, words::PROGRAM_TIMEOUT)
            }
            local::Failure::Failed(message) => AppError::new(ErrorCode::TaggingLost, message),
        })?;
        program_row(t, reply, made_at)
    } else {
        let b = backend.as_deref_mut().ok_or_else(stopped)?;
        let image = TagImage {
            rgb: &rgb,
            name: &name,
        };
        let limit = match t.work {
            Work::Describe => shared.limits.describe,
            Work::Detect(_) => shared.limits.keywords,
            Work::MatchWords(..) => shared.limits.keywords,
            Work::Classify(s) if s.closer => shared.limits.species * CLOSER_RUNS,
            Work::Classify(_) => shared.limits.species,
            Work::Program(_, limit, _) => limit,
        };
        let mut result = Err(AppError::new(
            ErrorCode::TaggingLost,
            words::tagging_lost(m.label),
        ));
        for _ in 0..2 {
            if !ensure_loaded_reply(shared, b, m, (epoch, generation, id), Some(&job.reply)) {
                return Err(if current() {
                    AppError::new(
                        ErrorCode::ModelLoadFailed,
                        words::model_load_failed(m.label),
                    )
                } else {
                    stopped()
                });
            }
            if !ensure_prepared_reply(shared, b, t, (epoch, generation, id), Some(&job.reply)) {
                return Err(if current() {
                    AppError::new(ErrorCode::ModelLoadFailed, words::LIST_NOT_READY)
                } else {
                    stopped()
                });
            }
            let deadline = Deadline::new(limit, Arc::clone(stop));
            running(
                shared,
                epoch,
                generation,
                RunKind::Regenerate,
                id,
                Some(t),
                m,
                limit,
                Some(&job.reply),
            );
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                run_tagger(b, t, &image, &deadline, made_at)
            }));
            if !returned(shared, epoch) || !current() {
                return Err(stopped());
            }
            match outcome {
                Ok(Ok(row)) => {
                    result = Ok(row);
                    break;
                }
                Ok(Err(BackendError::Photo(message))) => {
                    return Err(AppError::new(ErrorCode::TaggingLost, message));
                }
                Ok(Err(BackendError::Timeout)) => {
                    b.unload(m.id);
                    shared.set_text(b);
                    return Err(AppError::new(
                        ErrorCode::TaggingTimeout,
                        words::tagging_timeout(m.label),
                    ));
                }
                Ok(Err(
                    BackendError::Lost(_) | BackendError::Load(_) | BackendError::NotYet { .. },
                ))
                | Err(_) => {
                    b.unload(m.id);
                    shared.set_text(b);
                }
            }
        }
        result?
    };
    if row.status != store::Status::Done {
        return Err(AppError::new(
            ErrorCode::TaggingLost,
            row.error.as_deref().unwrap_or(words::TAGGER_NOT_READY),
        ));
    }
    if !current() {
        return Err(stopped());
    }
    row.options_hash = Some(t.options_hash.clone());
    let written = work.album.db().write(move |tx| {
        if store::file_key(tx, id)? != seen {
            return Err(AppError::new(ErrorCode::TaggingLost, words::PHOTO_CHANGED));
        }
        store::write_forced(tx, id, &[row])
    })?;
    work.album.vectors().stale(written.clone());
    work.album.sidecars().mark(written);
    {
        let mut s = shared.lock();
        s.losses.remove(&t.id);
        s.tags_pending = true;
        s.last_tags_at = None;
        s.rebuild();
    }
    shared.flush_tags(true);
    shared.publish(true);
    Ok(())
}

/// Regenerate on the tagging thread: up to two attempts, the second only
/// after a lost model; the new sentence goes to the row and every copy's.
fn regenerate(
    shared: &Shared,
    b: &mut dyn TagBackend,
    work: &AlbumWork,
    job: &Job,
    generation: u64,
    stop: &Arc<AtomicBool>,
    epoch: u64,
) -> AppResult<()> {
    let m = job.model;
    let id = job.id;
    let Some((tagger, _)) = job.tagger.clone() else {
        return Err(stopped());
    };
    let current = || {
        let s = shared.lock();
        s.generation == generation && s.epoch == epoch && !stop.load(Ordering::Relaxed)
    };
    let (rgb, name) = match work.pictures.picture(id) {
        Picture::Ready(rgb, name) => (rgb, name),
        Picture::Gone => {
            return Err(AppError::new(
                ErrorCode::PhotoNotFound,
                crate::text::photo::NOT_FOUND,
            ));
        }
        Picture::Unreadable(_) => return Err(AppError::internal(words::COULD_NOT_READ_PHOTO)),
    };
    let image = TagImage {
        rgb: &rgb,
        name: &name,
    };
    for attempt in 1..=2 {
        if !ensure_loaded_reply(shared, b, m, (epoch, generation, id), Some(&job.reply)) {
            if !current() {
                return Err(stopped());
            }
            return Err(AppError::new(
                ErrorCode::ModelLoadFailed,
                words::model_load_failed(m.label),
            ));
        }
        let deadline = Deadline::new(shared.limits.caption, Arc::clone(stop));
        running(
            shared,
            epoch,
            generation,
            RunKind::Regenerate,
            id,
            None,
            m,
            shared.limits.caption,
            Some(&job.reply),
        );
        let outcome = catch_unwind(AssertUnwindSafe(|| b.caption(m.id, &image, &deadline)));
        if !returned(shared, epoch) || !current() {
            return Err(stopped());
        }
        match outcome {
            Ok(Ok(text)) => {
                let text = text.trim().to_owned();
                if text.is_empty() {
                    return Err(AppError::new(
                        ErrorCode::EmptyDescription,
                        words::empty_description(m.label),
                    ));
                }
                let model = m.id;
                let made_at = store::now_ms();
                let tagger = tagger.clone();
                let written = work.album.db().write(move |tx| {
                    store::set_description(tx, id, (&tagger, model), &text, made_at)
                })?;
                work.album.sidecars().mark(written);
                {
                    let mut s = shared.lock();
                    s.tags_pending = true;
                    s.last_tags_at = None;
                }
                shared.flush_tags(true);
                return Ok(());
            }
            Ok(Err(BackendError::Timeout)) => {
                b.unload(m.id);
                shared.set_text(b);
                return Err(AppError::new(
                    ErrorCode::TaggingTimeout,
                    words::tagging_timeout(m.label),
                ));
            }
            Ok(Err(BackendError::Photo(message))) => {
                return Err(AppError::new(ErrorCode::TaggingLost, message));
            }
            Ok(Err(
                BackendError::Lost(_) | BackendError::Load(_) | BackendError::NotYet { .. },
            ))
            | Err(_) => {
                b.unload(m.id);
                shared.set_text(b);
                if attempt == 2 {
                    return Err(AppError::new(
                        ErrorCode::TaggingLost,
                        words::tagging_lost(m.label),
                    ));
                }
            }
        }
    }
    Err(AppError::new(
        ErrorCode::TaggingLost,
        words::tagging_lost(m.label),
    ))
}

/// Loads `model` for search by meaning's text side.
fn load_text(
    shared: &Shared,
    b: &mut dyn TagBackend,
    model: &'static ModelChoice,
    turn: (u64, u64, i64),
) -> AppResult<()> {
    if ensure_loaded(shared, b, model, turn) {
        shared.set_text(b);
        Ok(())
    } else {
        Err(AppError::new(
            ErrorCode::ModelLoadFailed,
            words::model_load_failed(model.label),
        ))
    }
}

/// Done and failed, for each photo that counts (eligible, in scope).
fn states(
    album: &Album,
    ids: &[i64],
    keys: &[store::Key<'_>],
    scope: &str,
) -> Vec<Option<(bool, bool)>> {
    album
        .db()
        .read(|c| {
            let mut out = Vec::new();
            for &id in ids {
                let eligible = c
                    .query_row(
                        &format!(
                            "SELECT 1 FROM photos p WHERE p.id = ?2 AND {}",
                            store::ELIGIBLE
                        ),
                        rusqlite::params![scope, id],
                        |_| Ok(()),
                    )
                    .is_ok();
                out.push(if eligible {
                    Some(store::photo_state(c, id, keys)?)
                } else {
                    None
                });
            }
            Ok(out)
        })
        .unwrap_or_default()
}

/// A tagger's run lost its model: the model is unloaded, and the tagger
/// stops after [`MAX_LOSSES`] in a row.
fn loss(shared: &Shared, b: Option<&mut dyn TagBackend>, t: &Active) {
    if let Some(b) = b {
        b.unload(t.model.id);
        if let Some(looker) = t.looker {
            b.unload(looker.id);
        }
        shared.set_text(b);
    }
    let mut s = shared.lock();
    let n = s.losses.entry(t.id.clone()).or_insert(0);
    *n += 1;
    if *n >= MAX_LOSSES {
        s.not_working.insert(t.id.clone());
    }
    drop(s);
    shared.publish(true);
}

/// One tagger on one picture: the row to store.
fn run_tagger(
    b: &mut dyn TagBackend,
    t: &Active,
    image: &TagImage,
    deadline: &Deadline,
    made_at: i64,
) -> Result<TagRow, BackendError> {
    let m = t.model;
    let mut row = TagRow::done(&t.id, &t.name, m.id, made_at);
    match &t.work {
        Work::Describe => {
            let d = b.describe(m.id, image, deadline)?;
            row.description = d.description;
            row.objects = d.objects;
            row.found = d.found;
        }
        Work::MatchWords(list, scoring) => {
            let k = b.match_words(m.id, &list.words(), scoring, image, deadline)?;
            if m.makes_vectors() {
                // A CLIP species model's length is its encoder's.
                let dim = m.dim.unwrap_or(k.vector.len() as u32);
                if !results::usable_vector(&k.vector, dim) {
                    return Ok(TagRow::failed(
                        &t.id,
                        &t.name,
                        m.id,
                        words::UNUSABLE_VECTOR,
                        made_at,
                    ));
                }
                row.vector = Some(k.vector);
            }
            row.keywords = k.keywords;
        }
        Work::Classify(scoring) => {
            let c = b.classify(m.id, scoring, image, deadline)?;
            row.keywords = c.keywords;
            row.found = c.parts;
        }
        Work::Detect(scoring) => {
            let result = b.detect(m.id, t.looker.map(|l| l.id), scoring, image, deadline)?;
            row.objects = result.objects;
            row.found = result.found;
        }
        Work::Program(..) => return Err(BackendError::Lost("not a model".into())),
    }
    Ok(row)
}

/// A Local program's reply as a row: the text as a description, the labels
/// as keywords, and any rectangles as found objects.
fn program_row(t: &Active, reply: local::ProgramReply, made_at: i64) -> TagRow {
    let mut row = TagRow::done(&t.id, &t.name, t.model.id, made_at);
    row.description = reply.text;
    let regions = reply.regions.unwrap_or_default();
    row.objects = results::object_counts(regions.iter().map(|region| region.label.as_str()));
    row.found = regions
        .into_iter()
        .map(|region| crate::regions::Found {
            label: region.label,
            score: region.score,
            at: region.rect,
            kind: crate::regions::Kind::Object,
            likeness: None,
        })
        .collect();
    row.keywords = reply
        .labels
        .into_iter()
        .map(|l| results::KeywordScore {
            label: l.label,
            score: l.score,
        })
        .collect();
    row
}

/// Pictures from the album's thumbnails: the medium thumbnail, made if it
/// is missing.
pub struct ThumbPictures {
    pub album: Arc<Album>,
    pub thumbs: crate::thumbs::Thumbs,
}

impl Pictures for ThumbPictures {
    fn path(&self, id: i64) -> Option<PathBuf> {
        let overlay = Mutex::new(crate::scan::memory::Overlay::default());
        crate::thumbs::lookup::by_id(&self.album, &overlay, id)
            .ok()
            .flatten()
            .map(|p| p.path)
            .filter(|p| p.exists())
    }

    fn picture(&self, id: i64) -> Picture {
        let overlay = Mutex::new(crate::scan::memory::Overlay::default());
        let photo = match crate::thumbs::lookup::by_id(&self.album, &overlay, id) {
            Ok(Some(p)) => p,
            _ => return Picture::Gone,
        };
        if !photo.path.exists() {
            return Picture::Gone;
        }
        let name = photo
            .rel_path
            .rsplit('/')
            .next()
            .unwrap_or(&photo.rel_path)
            .to_owned();
        match self
            .thumbs
            .background_thumbnail(&photo, crate::thumbs::Kind::Medium)
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
        {
            Some(img) => Picture::Ready(img.to_rgb8(), name),
            None => Picture::Unreadable(name),
        }
    }
}
