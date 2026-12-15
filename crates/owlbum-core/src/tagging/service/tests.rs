//! Tests of the service and the queue with the fake backend, the fake
//! catalogue and the fake server. Nothing here touches the network or a
//! real model.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;

use serde_json::Value;

use super::*;
use crate::album::{Album, OpenOptions};
use crate::scan::{Request, ScanEnv, Scanner};
use crate::tagging::backend::{BackendFactory, StartError};
use crate::tagging::download::fake::{FakeFetch, Fault};
use crate::tagging::fake::{self, FAKE_MODELS, FakeBackend, FakeControl};
use crate::tagging::runtime::{AlbumWork, Limits, Picture, Pictures, TaggingProgress};
use crate::tagging::store;

/// How long a test waits for work on another thread before it calls it stuck.
/// A wait ends as soon as the work is done, so this only has to be longer
/// than the slowest machine needs: on Windows CI, with the whole suite
/// writing to one disk, three photos took more than 10 s.
const PATIENCE: Duration = Duration::from_secs(60);

/// What a test does while an event is being sent.
type Hook = Box<dyn Fn(&'static str, &Value) + Send>;

#[derive(Default)]
struct Recorder(Mutex<Vec<(&'static str, Value)>>, Mutex<Option<Hook>>);

impl Emitter for Recorder {
    fn emit_json(&self, name: &'static str, payload: Value) {
        if let Some(hook) = self.1.lock().unwrap().as_ref() {
            hook(name, &payload);
        }
        self.0.lock().unwrap().push((name, payload));
    }
}

impl Recorder {
    fn named(&self, name: &str) -> Vec<Value> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
            .collect()
    }
}

/// Pictures named after the photo's file: a flat 8 × 8 picture, or none
/// for a file name starting `unreadable`.
struct NamedPictures(Arc<Album>);

impl Pictures for NamedPictures {
    fn picture(&self, id: i64) -> Picture {
        let name: Option<String> = self
            .0
            .db()
            .read(|c| {
                Ok(c.query_row(
                    "SELECT file_name FROM photos WHERE id = ?1 AND missing = 0",
                    [id],
                    |r| r.get(0),
                )
                .ok())
            })
            .unwrap_or(None);
        match name {
            None => Picture::Gone,
            Some(n) if n.starts_with("unreadable") => Picture::Unreadable(n),
            Some(n) => Picture::Ready(image::RgbImage::new(8, 8), n),
        }
    }
}

/// The fields drop in order: the tagging service (and its hold on the
/// album) first, the folder last.
struct Fx {
    tagging: Tagging,
    control: Arc<FakeControl>,
    fetch: Arc<FakeFetch>,
    events: Arc<Recorder>,
    scanner: Option<Arc<Scanner>>,
    scanning: Arc<AtomicBool>,
    factory_calls: Arc<AtomicUsize>,
    root: std::path::PathBuf,
    _tmp: tempfile::TempDir,
}

fn write_jpeg(path: &Path, shade: u8) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut img = image::RgbImage::new(32, 24);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = image::Rgb([shade, (x * 7) as u8, (y * 9) as u8]);
    }
    img.save(path).unwrap();
}

impl Fx {
    fn new(files: &[&str]) -> Self {
        Self::with_limits(
            files,
            Limits {
                progress_event: Duration::ZERO,
                tags_event: Duration::from_secs(5),
                ..Limits::default()
            },
        )
    }

    fn with_limits(files: &[&str], limits: Limits) -> Self {
        Self::build(files, limits, &[])
    }

    /// With custom models already added (`custom.json` written first).
    fn with_custom(files: &[&str], custom: &[hf::Entry]) -> Self {
        Self::build(
            files,
            Limits {
                progress_event: Duration::ZERO,
                ..Limits::default()
            },
            custom,
        )
    }

    fn build(files: &[&str], limits: Limits, custom: &[hf::Entry]) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("album");
        for (i, f) in files.iter().enumerate() {
            write_jpeg(&root.join(f), (i * 37) as u8);
        }
        std::fs::create_dir_all(&root).unwrap();
        let data = AppData::open(&tmp.path().join("data")).unwrap();
        if !custom.is_empty() {
            custom::save(&data.dir().join("models"), custom).unwrap();
        }
        let control = Arc::new(FakeControl::default());
        let events = Arc::new(Recorder::default());
        let fetch = Arc::new(FakeFetch::serving(FAKE_MODELS));
        let factory_calls = Arc::new(AtomicUsize::new(0));
        let factory: BackendFactory = {
            let control = Arc::clone(&control);
            let calls = Arc::clone(&factory_calls);
            Arc::new(move || {
                calls.fetch_add(1, Ordering::Relaxed);
                Ok(Box::new(FakeBackend::new(Arc::clone(&control)))
                    as Box<dyn crate::tagging::backend::TagBackend>)
            })
        };
        let runtime = Runtime::new(
            factory,
            data.dir().join("models"),
            1,
            events.clone(),
            limits,
        );
        let tagging = Tagging::new(
            data,
            fake::catalogue(),
            fetch.clone(),
            events.clone(),
            runtime,
        )
        // The real limit: no test here stalls on purpose, and a short one
        // fails downloads on a slow machine (issue 222).
        .with_stall(crate::tagging::download::STALL);
        Self {
            tagging,
            control,
            fetch,
            events,
            scanner: None,
            scanning: Arc::new(AtomicBool::new(false)),
            factory_calls,
            root,
            _tmp: tmp,
        }
    }

    /// Opens and scans the album, gives it to the queue and presses Start
    /// tagging.
    fn open(&mut self) {
        self.open_idle();
        self.tagging.runtime().start();
    }

    /// Opens and scans the album and gives it to the queue, without Start
    /// tagging: nothing is tagged yet (#299).
    fn open_idle(&mut self) {
        let album = Album::open(&self.root, &OpenOptions::default()).unwrap();
        let scanner = Arc::new(Scanner::new(
            Arc::new(album),
            ScanEnv::new(self.events.clone()),
        ));
        scanner.scan_and_wait(Request::default());
        let album = Arc::clone(scanner.album());
        let scanning = Arc::clone(&self.scanning);
        self.tagging.runtime().attach(Some(AlbumWork {
            pictures: Arc::new(NamedPictures(Arc::clone(&album))),
            album,
            scanning: Arc::new(move || scanning.load(Ordering::Relaxed)),
        }));
        self.scanner = Some(scanner);
    }

    fn album(&self) -> &Arc<Album> {
        self.scanner.as_ref().unwrap().album()
    }

    fn id(&self, name: &str) -> i64 {
        self.album()
            .db()
            .read(|c| {
                Ok(
                    c.query_row("SELECT id FROM photos WHERE file_name = ?1", [name], |r| {
                        r.get(0)
                    })
                    .unwrap(),
                )
            })
            .unwrap()
    }

    /// Installs and verifies fake models and makes the list of earlier
    /// versions' parts with them.
    fn choose(&self, describe: Option<&str>, keywords: Option<&str>) {
        for id in [describe, keywords].into_iter().flatten() {
            self.install(id);
        }
        set_parts(&self.tagging, describe, keywords).unwrap();
    }

    /// Installs and verifies a fake model.
    fn install(&self, id: &str) {
        let m = self.tagging.catalogue().get(id).unwrap();
        fake::install(self.tagging.models_dir(), m);
        install::verify(&install::model_dir(self.tagging.models_dir(), m), m, false);
    }

    fn status(&self) -> TaggingProgress {
        self.tagging.runtime().status()
    }

    /// Waits until `f` holds, for up to [`PATIENCE`].
    fn until(&self, what: &str, f: impl Fn(&TaggingProgress) -> bool) -> TaggingProgress {
        let start = Instant::now();
        loop {
            let s = self.status();
            if f(&s) {
                return s;
            }
            assert!(start.elapsed() < PATIENCE, "waited for {what}: {s:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn finished(&self) -> TaggingProgress {
        self.until("the queue to finish", |s| {
            s.total > 0 && s.done + s.failed == s.total && !s.running
        })
    }

    /// The row of the tagger made by [`set_parts`] for `model`.
    fn row(&self, name: &str, model: &str) -> Option<store::TagRow> {
        let method = self.tagging.catalogue().get(model).map(|m| m.method);
        let tagger = match method.unwrap_or(Method::Classify) {
            Method::Describe => tagger::DESCRIBE_ID,
            Method::MatchWords => tagger::KEYWORDS_ID,
            _ => tagger::SPECIES_ID,
        };
        self.tagger_row(name, tagger, model)
    }

    fn tagger_row(&self, name: &str, tagger: &str, model: &str) -> Option<store::TagRow> {
        let id = self.id(name);
        self.album()
            .db()
            .read(|c| store::row(c, id, tagger, model))
            .unwrap()
    }

    fn rows(&self) -> i64 {
        self.album()
            .db()
            .read(|c| {
                Ok(c.query_row("SELECT count(*) FROM tags", [], |r| r.get(0))
                    .unwrap())
            })
            .unwrap()
    }
}

impl Drop for Fx {
    fn drop(&mut self) {
        self.tagging.shutdown();
        self.tagging.runtime().attach(None);
        if let Some(s) = self.scanner.take() {
            s.cancel();
        }
    }
}

const D: &str = "fake-describe-small";
const K: &str = "fake-keywords-small";

// -------------------------------------------------------------- boxes --

#[test]
fn boxes_are_kept_unless_the_file_changed_while_the_model_ran() {
    // Issue 330: an edit saved into the file meanwhile moved the pixels.
    let mut fx = Fx::new(&["a dog.jpg"]);
    fx.choose(Some(D), None);
    fx.open();
    fx.finished();
    let key = (tagger::DESCRIBE_ID, D);
    let id = fx.id("a dog.jpg");
    let boxes = |fx: &Fx| {
        fx.album()
            .db()
            .read(|c| crate::regions::found(c, id, key))
            .unwrap()
            .len()
    };
    assert_eq!(boxes(&fx), 2);

    let mut fx = Fx::new(&["a dog.jpg"]);
    fx.choose(Some(D), None);
    fx.control.set_delay(Duration::from_secs(60));
    fx.open();
    fx.until("the run to begin", |_| !fx.control.runs().is_empty());
    fx.album()
        .db()
        .write(|tx| {
            tx.execute("UPDATE photos SET file_key = 'saved'", [])
                .map_err(AppError::internal)
        })
        .unwrap();
    fx.control.set_delay(Duration::ZERO);
    fx.finished();
    assert_eq!(boxes(&fx), 0);
    assert_eq!(fx.row("a dog.jpg", D).unwrap().objects[0].count, 2);
}

// ------------------------------------------------------------- models --

#[test]
fn models_state_lists_the_catalogue_and_checks_unverified_models() {
    let fx = Fx::new(&[]);
    let s = fx.tagging.models();
    assert_eq!(s.models.len(), 5);
    assert!(s.models.iter().all(|m| m.state == InstallState::Absent));
    let m = fake::catalogue().get(K).unwrap();
    fake::install(fx.tagging.models_dir(), m);
    let first = fx.tagging.models();
    let k = first.models.iter().find(|x| x.id == K).unwrap();
    assert_eq!(k.state, InstallState::Checking);
    assert_eq!(k.bytes_present, m.bytes());
    let start = Instant::now();
    while fx
        .tagging
        .models()
        .models
        .iter()
        .find(|x| x.id == K)
        .unwrap()
        .state
        != InstallState::Ok
    {
        assert!(start.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn add_checks_the_tagger_and_takes_the_ids_of_the_old_parts() {
    let fx = Fx::new(&[]);
    let refused = |d: TaggerDraft| fx.tagging.add_tagger(&d).unwrap_err();
    assert_eq!(
        field(&refused(draft("A", Method::Describe, "nope"))),
        "model"
    );
    assert_eq!(
        field(&refused(draft("A", Method::Describe, K))),
        "model",
        "a keywords model does not describe"
    );
    assert_eq!(
        field(&refused(draft("A", Method::LocalProgram, D))),
        "program",
        "a Local program needs its command or address"
    );
    assert_eq!(field(&refused(draft("  ", Method::Describe, D))), "name");
    assert_eq!(field(&refused(draft("Tag", Method::Describe, D))), "name");
    assert_eq!(field(&refused(draft("a:b", Method::Describe, D))), "name");
    assert_eq!(field(&refused(own_words("Water", K, &[" "]))), "words");
    assert_eq!(field(&refused(own_words("Water", D, &["lake"]))), "model");

    // A model that is not downloaded yet may be chosen: the tagger waits.
    let list = fx
        .tagging
        .add_tagger(&draft(" Description ", Method::Describe, D))
        .unwrap();
    assert_eq!(list.taggers[0].id, tagger::DESCRIBE_ID);
    assert_eq!(list.taggers[0].name, "Description");
    assert!(fx.tagging.runtime().active().is_empty());
    assert_eq!(
        field(&refused(draft(
            "description",
            Method::Describe,
            "fake-describe-large"
        ))),
        "name"
    );
    let list = fx
        .tagging
        .add_tagger(&draft("Captions", Method::Describe, "fake-describe-large"))
        .unwrap();
    let captions = list.taggers[1].id.clone();
    assert!(
        captions.starts_with("t-") && captions.len() == 14,
        "{captions}"
    );
    let list = fx
        .tagging
        .add_tagger(&own_words("Water", K, &[" Lake ", "lake", "River  Bank"]))
        .unwrap();
    let water = &list.taggers[2];
    assert!(
        water.id.starts_with("t-"),
        "own words are not the keywords part"
    );
    assert_eq!(water.options.own_words, ["lake", "river bank"]);
    let list = fx
        .tagging
        .add_tagger(&draft("Keywords", Method::MatchWords, K))
        .unwrap();
    assert_eq!(list.taggers[3].id, tagger::KEYWORDS_ID);
    let options = |threshold, max_labels| TaggerDraft {
        options: tagger::TaggerOptions {
            threshold,
            max_labels,
            ..tagger::TaggerOptions::default()
        },
        ..draft("More", Method::MatchWords, K)
    };
    assert_eq!(field(&refused(options(Some(0.0), None))), "threshold");
    assert_eq!(field(&refused(options(None, Some(0)))), "max_labels");
    assert_eq!(field(&refused(options(None, Some(101)))), "max_labels");
    // Saved in the settings.
    assert_eq!(fx.tagging.models().taggers.taggers.len(), 4);
}

#[test]
fn update_move_pause_and_remove_change_the_saved_list() {
    let fx = Fx::new(&[]);
    fx.install(K);
    set_parts(&fx.tagging, Some(D), Some(K)).unwrap();
    let list = fx
        .tagging
        .add_tagger(&own_words("Water", K, &["lake"]))
        .unwrap();
    let water = list.taggers[2].id.clone();
    let ids = |l: &TaggerList| l.taggers.iter().map(|t| t.id.clone()).collect::<Vec<_>>();

    // Update keeps the id; the name stays unique.
    let list = fx
        .tagging
        .update_tagger(&water, &own_words("Lakes", K, &["lake", "pond"]))
        .unwrap();
    assert_eq!(list.taggers[2].id, water);
    assert_eq!(list.taggers[2].name, "Lakes");
    assert_eq!(list.taggers[2].options.own_words, ["lake", "pond"]);
    let e = fx
        .tagging
        .update_tagger(&water, &own_words("keywords", K, &["lake"]))
        .unwrap_err();
    assert_eq!(field(&e), "name");
    assert_eq!(
        fx.tagging
            .update_tagger("t-000000000000", &own_words("X", K, &["lake"]))
            .unwrap_err()
            .code,
        ErrorCode::NoSuchTagger
    );

    // Move.
    let list = fx.tagging.move_tagger(&water, 0).unwrap();
    assert_eq!(ids(&list), [water.as_str(), "describe", "keywords"]);
    let list = fx.tagging.move_tagger(&water, 99).unwrap();
    assert_eq!(ids(&list), ["describe", "keywords", water.as_str()]);

    // Pause: kept, saved, and not run.
    let active = |fx: &Fx| -> Vec<String> {
        fx.tagging
            .runtime()
            .active()
            .into_iter()
            .map(|a| a.id)
            .collect()
    };
    assert_eq!(active(&fx), ["keywords", water.as_str()]);
    let list = fx.tagging.pause_tagger(tagger::KEYWORDS_ID, true).unwrap();
    assert!(list.taggers[1].paused);
    assert_eq!(active(&fx), [water.as_str()]);
    fx.tagging.pause_tagger(tagger::KEYWORDS_ID, false).unwrap();

    // Search by meaning: the first that can, or the user's pick.
    let list = fx.tagging.taggers();
    assert_eq!(list.meaning.as_deref(), Some(tagger::KEYWORDS_ID));
    assert_eq!(list.meaning_choice, None);
    let list = fx.tagging.set_meaning(Some(&water)).unwrap();
    assert_eq!(list.meaning.as_deref(), Some(water.as_str()));
    assert_eq!(list.meaning_choice.as_deref(), Some(water.as_str()));
    let e = fx
        .tagging
        .set_meaning(Some(tagger::DESCRIBE_ID))
        .unwrap_err();
    assert_eq!(field(&e), "meaning");
    // A paused pick gives way to the first that can.
    fx.tagging.pause_tagger(&water, true).unwrap();
    assert_eq!(
        fx.tagging.taggers().meaning.as_deref(),
        Some(tagger::KEYWORDS_ID)
    );

    // Remove; a removed pick is forgotten.
    let list = fx.tagging.remove_tagger(&water).unwrap();
    assert_eq!(ids(&list), ["describe", "keywords"]);
    assert_eq!(list.meaning_choice, None);
    assert_eq!(
        fx.tagging.remove_tagger(&water).unwrap_err().code,
        ErrorCode::NoSuchTagger
    );
}

#[test]
fn a_download_installs_and_reports_progress() {
    let fx = Fx::new(&[]);
    assert_eq!(
        fx.tagging.download("nope").unwrap_err().code,
        ErrorCode::NoSuchModel
    );
    fx.tagging.download(K).unwrap();
    let start = Instant::now();
    while fx
        .events
        .named("download_progress")
        .last()
        .is_none_or(|v| v["finished"] != true)
    {
        assert!(start.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(10));
    }
    let last = fx.events.named("download_progress").pop().unwrap();
    assert_eq!(last["error"], Value::Null);
    assert_eq!(last["received"], last["total"]);
    let s = fx.tagging.models();
    assert_eq!(
        s.models.iter().find(|m| m.id == K).unwrap().state,
        InstallState::Ok
    );
    assert!(s.downloading.is_none());
    set_parts(&fx.tagging, None, Some(K)).unwrap();
}

#[test]
fn a_finished_download_has_made_room_for_the_next_when_it_says_so() {
    let fx = Fx::new(&[]);
    let (tx, rx) = std::sync::mpsc::channel();
    let tagging = fx.tagging.clone();
    *fx.events.1.lock().unwrap() = Some(Box::new(move |name, v| {
        if name == "download_progress" && v["finished"] == true {
            let _ = tx.send(tagging.models().downloading.is_none());
        }
    }));
    fx.tagging.download(K).unwrap();
    let free = rx.recv_timeout(PATIENCE);
    *fx.events.1.lock().unwrap() = None;
    assert_eq!(free, Ok(true));
}

#[test]
fn started_before_its_models_are_here_tagging_goes_on_as_each_arrives() {
    // Issue 329: one button adds the taggers, downloads their models one
    // after the other and starts; nothing else is asked for.
    let mut fx = Fx::new(&["a dog.jpg", "lake.jpg"]);
    set_parts(&fx.tagging, Some(D), Some(K)).unwrap();
    fx.open_idle();
    fx.tagging.download(K).unwrap();
    fx.tagging.runtime().start();
    let start = Instant::now();
    while fx.row("lake.jpg", K).is_none() || fx.row("a dog.jpg", K).is_none() {
        assert!(start.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(fx.row("lake.jpg", D).is_none());
    let s = fx.status();
    assert!(
        s.started && s.problem.is_none() && s.not_working.is_empty(),
        "{s:?}"
    );
    fx.tagging.download(D).unwrap();
    let start = Instant::now();
    while fx.row("lake.jpg", D).is_none() || fx.row("a dog.jpg", D).is_none() {
        assert!(start.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(10));
    }
    let s = fx.finished();
    assert!(s.problem.is_none() && s.not_working.is_empty(), "{s:?}");
    assert_eq!((s.done, s.failed), (2, 0));
}

#[test]
fn a_failed_download_is_worded_and_cleared_by_the_next() {
    let fx = Fx::new(&[]);
    fx.fetch.set_fault(Fault::NotFound);
    fx.tagging.download(K).unwrap();
    let start = Instant::now();
    while fx.tagging.models().error.is_none() {
        assert!(start.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        fx.tagging.models().error.as_deref(),
        Some("Couldn't download Fake keywords small: Hugging Face answered 404 for model.bin.")
    );
    fx.fetch.set_fault(Fault::None);
    fx.tagging.download(K).unwrap();
    assert_eq!(fx.tagging.models().error, None);
    fx.tagging.cancel_download();
}

#[test]
fn one_download_at_a_time_and_cancel_returns_after_it_stopped() {
    let fx = Fx::new(&[]);
    fx.fetch.set_fault(Fault::Stall);
    let fx2 = Tagging::with_stall(fx.tagging.clone(), Duration::from_secs(30));
    fx2.download(K).unwrap();
    assert_eq!(fx2.download(D).unwrap_err().code, ErrorCode::DownloadBusy);
    std::thread::sleep(Duration::from_millis(50));
    fx2.cancel_download();
    let s = fx2.models();
    assert!(s.downloading.is_none());
    assert_eq!(s.error, None, "cancel is not an error");
    fx2.download(D).unwrap();
    fx2.cancel_download();
}

#[test]
fn remove_deletes_the_files_and_drops_its_taggers() {
    let fx = Fx::new(&[]);
    fx.choose(None, Some(K));
    assert_eq!(
        fx.tagging.remove("nope").unwrap_err().code,
        ErrorCode::NoSuchModel
    );
    fx.tagging.remove(K).unwrap();
    assert!(fx.tagging.taggers().taggers.is_empty());
    assert!(!fx.tagging.models_dir().join(K).exists());
}

// -------------------------------------------------------------- queue --

#[test]
fn the_queue_runs_every_job_and_counts() {
    let mut fx = Fx::new(&["lake.jpg", "harbour boats.jpg", "sub/dog park.jpg"]);
    fx.choose(Some(D), Some(K));
    fx.open();
    let s = fx.finished();
    assert_eq!((s.total, s.done, s.failed), (3, 3, 0));
    let d = fx.row("lake.jpg", D).unwrap();
    assert_eq!(d.description.as_deref(), Some("A picture of lake."));
    assert_eq!(d.objects[0].label, "lake");
    let k = fx.row("harbour boats.jpg", K).unwrap();
    assert_eq!(k.keywords[0].label, "harbour");
    assert_eq!(fx.control.runs().len(), 6);
    // The labels and search follow.
    let id = fx.id("lake.jpg");
    let labels: Vec<String> = fx
        .album()
        .db()
        .read(|c| {
            let mut st = c
                .prepare("SELECT label FROM photo_labels WHERE photo_id = ?1 ORDER BY kind")
                .unwrap();
            Ok(st
                .query_map([id], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect())
        })
        .unwrap();
    assert_eq!(labels, ["lake", "lake"]);
    assert!(
        fx.events
            .named("album_changed")
            .iter()
            .any(|v| v["reason"] == "tags")
    );
    assert!(!fx.events.named("tagging_progress").is_empty());
}

#[test]
fn focus_comes_before_scan_order() {
    let mut fx = Fx::new(&["a.jpg", "b.jpg", "c.jpg", "d.jpg"]);
    fx.control.set_delay(Duration::from_millis(30));
    fx.choose(None, Some(K));
    // Opening clears the pause, so the queue is held by a scan instead
    // until the focus is set: nothing may start before it.
    fx.scanning.store(true, Ordering::Relaxed);
    fx.open();
    let d = fx.id("d.jpg");
    let c = fx.id("c.jpg");
    fx.tagging.runtime().focus(&[d, c]);
    fx.scanning.store(false, Ordering::Relaxed);
    fx.tagging.runtime().pause(false);
    fx.finished();
    let names: Vec<String> = fx.control.runs().into_iter().map(|(_, n)| n).collect();
    assert_eq!(names, ["d.jpg", "c.jpg", "a.jpg", "b.jpg"]);
}

#[test]
fn nothing_is_tagged_until_start_tagging_not_even_the_photos_in_view() {
    let mut fx = Fx::new(&["a.jpg", "b.jpg", "c.jpg"]);
    fx.choose(None, Some(K));
    fx.open_idle();
    let c = fx.id("c.jpg");
    fx.tagging.runtime().focus(&[c]);
    let s = fx.until("the counts", |s| s.total == 3);
    assert!(!s.started && !s.running && !s.paused, "{s:?}");
    // Past the queue's 500 ms wait.
    std::thread::sleep(Duration::from_millis(700));
    assert!(fx.control.runs().is_empty(), "not started");
    assert!(!fx.status().running);
    fx.tagging.runtime().start();
    let s = fx.finished();
    assert!(s.started);
    assert_eq!(s.done, 3);
    let names: Vec<String> = fx.control.runs().into_iter().map(|(_, n)| n).collect();
    assert_eq!(
        names,
        ["c.jpg", "a.jpg", "b.jpg"],
        "the photo in view first"
    );
    assert!(
        fx.events
            .named("tagging_progress")
            .iter()
            .any(|v| v["started"] == true)
    );
}

#[test]
fn opening_again_waits_for_start_and_regenerate_works_before_it() {
    let mut fx = Fx::new(&["lake.jpg"]);
    fx.choose(Some(D), None);
    fx.open();
    fx.finished();
    let before = fx.control.runs().len();
    fx.tagging.runtime().attach(None);
    fx.scanner = None;
    write_jpeg(&fx.root.join("b.jpg"), 2);
    fx.open_idle();
    let s = fx.until("the counts", |s| s.total == 2);
    assert!(!s.started);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(
        fx.control.runs().len(),
        before,
        "the new photo waits for Start"
    );
    // On demand, a photo can still be described again.
    let id = fx.id("lake.jpg");
    let t = fx.tagging.regenerate(fx.album(), id, None).unwrap();
    assert!(section(&t, tagger::DESCRIBE_ID).description.is_some());
    assert!(!fx.status().started);
    fx.tagging.runtime().start();
    assert_eq!(fx.finished().done, 2);
}

#[test]
fn nothing_runs_while_paused_or_scanning() {
    let mut fx = Fx::new(&["a.jpg", "b.jpg"]);
    fx.choose(None, Some(K));
    fx.scanning.store(true, Ordering::Relaxed);
    fx.open();
    fx.until("the counts", |s| s.total == 2);
    std::thread::sleep(Duration::from_millis(100));
    assert!(fx.control.runs().is_empty(), "a scan is running");
    fx.tagging.runtime().pause(true);
    fx.scanning.store(false, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(700));
    assert!(fx.control.runs().is_empty(), "paused");
    assert!(fx.status().paused);
    fx.tagging.runtime().pause(false);
    assert_eq!(fx.finished().done, 2);
}

#[test]
fn a_view_only_album_is_not_tagged() {
    let mut fx = Fx::new(&["a.jpg"]);
    fx.choose(None, Some(K));
    // Open once so the database exists, then open view-only.
    fx.open();
    fx.finished();
    fx.tagging.runtime().attach(None);
    fx.scanner = None;
    std::fs::write(
        fx.root.join("b.jpg"),
        std::fs::read(fx.root.join("a.jpg")).unwrap(),
    )
    .unwrap();
    let options = OpenOptions {
        view_only: true,
        ..OpenOptions::default()
    };
    let album = Arc::new(Album::open(&fx.root, &options).unwrap());
    assert!(album.is_view_only());
    fx.tagging.runtime().attach(Some(AlbumWork {
        pictures: Arc::new(NamedPictures(Arc::clone(&album))),
        album,
        scanning: Arc::new(|| false),
    }));
    fx.tagging.runtime().start();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(fx.status().total, 0);
    assert_eq!(fx.control.runs().len(), 1);
    fx.tagging.runtime().attach(None);
}

#[test]
fn failures_store_rows_losses_stop_the_part_and_restart_clears() {
    let mut fx = Fx::new(&["fail-cat.jpg", "unreadable.jpg", "ok.jpg"]);
    fx.choose(None, Some(K));
    fx.open();
    let s = fx.finished();
    assert_eq!((s.total, s.done, s.failed), (3, 1, 2));
    let r = fx.row("fail-cat.jpg", K).unwrap();
    assert_eq!(r.status, store::Status::Failed);
    assert_eq!(
        r.error.as_deref(),
        Some("The fake model refused this picture.")
    );
    assert_eq!(
        fx.row("unreadable.jpg", K).unwrap().error.as_deref(),
        Some("Couldn't read the photo.")
    );
    // Not retried by itself; Try failed photos again clears and re-runs.
    let before = fx.control.runs().len();
    assert_eq!(fx.tagging.runtime().retry_failed().unwrap(), 2);
    let s = fx.until("the retry", |s| {
        s.failed == 2 && !s.running && fx.control.runs().len() > before
    });
    assert_eq!(s.done, 1);
}

#[test]
fn three_losses_stop_a_part_and_two_then_a_success_do_not() {
    let mut fx = Fx::new(&["lost-a.jpg", "lost-b.jpg", "lost-c.jpg"]);
    fx.control.set_lost(2);
    fx.choose(None, Some(K));
    fx.open();
    let s = fx.finished();
    assert_eq!(s.done, 3, "two losses, then a success");
    assert!(s.not_working.is_empty());

    let mut fx = Fx::new(&["lost-a.jpg", "lost-b.jpg"]);
    fx.control.set_lost(100);
    fx.choose(None, Some(K));
    fx.open();
    let s = fx.until("the part to stop", |s| {
        !s.not_working.is_empty() && !s.running
    });
    assert_eq!(s.not_working, [tagger::KEYWORDS_ID]);
    assert_eq!(fx.rows(), 0, "a loss writes no row");
    fx.control.set_lost(0);
    fx.tagging.runtime().restart();
    assert_eq!(fx.finished().done, 2);
}

#[test]
fn a_timeout_stores_a_failed_row_and_counts_as_a_loss() {
    let mut fx = Fx::new(&["slow-a.jpg", "ok.jpg"]);
    fx.choose(Some(D), None);
    fx.open();
    let s = fx.finished();
    assert_eq!((s.done, s.failed), (1, 1));
    assert_eq!(
        fx.row("slow-a.jpg", D).unwrap().error.as_deref(),
        Some("Tagging this photo took too long.")
    );
}

#[test]
fn a_failed_load_stops_the_part_at_once() {
    let mut fx = Fx::new(&["a.jpg"]);
    fx.control.fail_next_load();
    fx.choose(Some(D), None);
    fx.open();
    let s = fx.until("the part to stop", |s| {
        s.not_working == [tagger::DESCRIBE_ID]
    });
    assert_eq!(s.done, 0);
    assert_eq!(fx.tagging.models().not_working, [tagger::DESCRIBE_ID]);
    fx.tagging.runtime().restart();
    assert_eq!(fx.finished().done, 1);
}

/// A Match words draft over another list.
fn with_list(name: &str, model: &str, list: tagger::WordList) -> TaggerDraft {
    TaggerDraft {
        options: tagger::TaggerOptions {
            words: Some(list),
            ..tagger::TaggerOptions::default()
        },
        ..draft(name, Method::MatchWords, model)
    }
}

#[test]
fn a_word_list_is_made_ready_once_before_the_first_photo() {
    let mut fx = Fx::new(&["robin lake.jpg", "owl.jpg"]);
    fx.install(K);
    set_parts(&fx.tagging, None, None).unwrap();
    let list = fx
        .tagging
        .add_tagger(&with_list("Birds", K, tagger::WordList::Species))
        .unwrap();
    assert_eq!(list.taggers[0].id, tagger::SPECIES_ID);
    fx.tagging
        .add_tagger(&own_words("Water", K, &["lake"]))
        .unwrap();
    fx.open();
    assert_eq!(fx.finished().done, 2);
    // Each list once, however many photos: the keyword list needs none, and
    // the species list waits for the other tagger's photos.
    assert_eq!(
        fx.control.prepares(),
        [(K, "own:lake".to_owned()), (K, "species".to_owned())]
    );
    let birds = fx
        .tagger_row("robin lake.jpg", tagger::SPECIES_ID, K)
        .unwrap();
    assert_eq!(birds.keywords[0].label, "robin");
    let owl = fx.tagger_row("owl.jpg", tagger::SPECIES_ID, K).unwrap();
    assert_eq!(owl.keywords[0].label, "owl");
}

/// The runs so far, as "method name".
fn ran(fx: &Fx) -> Vec<String> {
    fx.control
        .runs()
        .into_iter()
        .map(|(m, n)| {
            let m = if m == Method::Describe { "D" } else { "K" };
            format!("{m} {}", n.trim_end_matches(".jpg"))
        })
        .collect()
}

#[test]
fn the_fast_jobs_go_over_the_album_first_then_the_slow_ones() {
    let mut fx = Fx::new(&["a.jpg", "b.jpg", "c.jpg"]);
    fx.choose(Some(D), Some(K));
    fx.open();
    let s = fx.finished();
    assert_eq!((s.done, s.step), (3, None));
    assert_eq!(ran(&fx), ["K a", "K b", "K c", "D a", "D b", "D c"]);
    // The page was told of each step, in order.
    let steps: Vec<(u64, u64, String)> = fx
        .events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|(n, v)| *n == "tagging_progress" && !v["step"].is_null())
        .map(|(_, v)| {
            let s = &v["step"];
            assert_eq!((&s["total"], &s["preparing"]), (&3.into(), &false.into()));
            (
                s["number"].as_u64().unwrap(),
                s["of"].as_u64().unwrap(),
                s["taggers"][0].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert!(steps.is_sorted(), "{steps:?}");
    assert_eq!(steps.first().unwrap().0, 1, "{steps:?}");
    assert_eq!(steps.last().unwrap().0, 2, "{steps:?}");
    assert_eq!(steps[0].1, 2);
    assert_ne!(steps[0].2, steps.last().unwrap().2);
}

#[test]
fn the_selected_photo_gets_every_job_and_the_screen_comes_first_in_each_step() {
    let mut fx = Fx::new(&["a.jpg", "b.jpg", "c.jpg", "d.jpg"]);
    fx.choose(Some(D), Some(K));
    // Held by a scan until the focus is set.
    fx.scanning.store(true, Ordering::Relaxed);
    fx.open();
    let (d, c) = (fx.id("d.jpg"), fx.id("c.jpg"));
    fx.tagging.runtime().focus(&[d, c]);
    fx.scanning.store(false, Ordering::Relaxed);
    fx.finished();
    assert_eq!(
        ran(&fx),
        ["K d", "D d", "K c", "K a", "K b", "D c", "D a", "D b"]
    );
}

#[test]
fn a_species_list_that_is_not_ready_holds_up_no_other_job() {
    let mut fx = Fx::new(&["robin.jpg", "owl.jpg"]);
    fx.install(D);
    fx.install(K);
    set_parts(&fx.tagging, Some(D), None).unwrap();
    // First in the list, and it still waits.
    fx.tagging
        .add_tagger(&with_list("Birds", K, tagger::WordList::Species))
        .unwrap();
    fx.tagging
        .add_tagger(&own_words("Water", K, &["owl"]))
        .unwrap();
    // The list never gets done until the test says so.
    fx.control.pause_prepare(usize::MAX);
    fx.open();
    let s = fx.until("the list being made ready", |s| {
        s.step.as_ref().is_some_and(|p| p.preparing && p.done > 0)
    });
    let step = s.step.unwrap();
    assert_eq!((step.number, step.of), (3, 3));
    assert_eq!((step.done, step.total), (10, 30));
    assert_eq!(step.taggers, ["Birds"]);
    assert!(s.running);
    assert_eq!(s.done, 0, "no photo has every job yet");
    // Every other job is finished and stored.
    assert_eq!(ran(&fx).len(), 4);
    for photo in ["robin.jpg", "owl.jpg"] {
        assert!(fx.row(photo, D).is_some(), "{photo}");
        assert!(fx.tagger_row(photo, tagger::SPECIES_ID, K).is_none());
    }
    // Regenerate and a new photo do not wait for it, or for its slice.
    fx.control.set_prepare_slice(Duration::from_secs(15));
    // The slice in hand was a short one; the next is long.
    std::thread::sleep(Duration::from_millis(100));
    let asked = Instant::now();
    fx.tagging
        .regenerate(fx.album(), fx.id("owl.jpg"), None)
        .unwrap();
    assert!(
        asked.elapsed() < Duration::from_secs(5),
        "{:?}",
        asked.elapsed()
    );
    write_jpeg(&fx.root.join("lake.jpg"), 200);
    fx.scanner
        .as_ref()
        .unwrap()
        .scan_and_wait(Request::default());
    fx.tagging.runtime().album_changed();
    fx.until("the new photo", |_| fx.row("lake.jpg", D).is_some());
    // Pause stops it between slices.
    fx.tagging.runtime().pause(true);
    fx.until("the pause", |s| !s.running);
    let n = fx.control.prepares().len();
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(fx.control.prepares().len(), n);
    // Once it is ready, its photos are tagged.
    fx.control.set_prepare_slice(Duration::ZERO);
    fx.control.pause_prepare(0);
    fx.tagging.runtime().pause(false);
    let s = fx.finished();
    assert_eq!((s.total, s.done, s.step), (3, 3, None));
    let birds = fx.tagger_row("robin.jpg", tagger::SPECIES_ID, K).unwrap();
    assert_eq!(birds.keywords[0].label, "robin");
}

#[test]
fn a_list_that_cannot_be_made_ready_stops_only_its_tagger() {
    let mut fx = Fx::new(&["robin lake.jpg"]);
    fx.install(K);
    set_parts(&fx.tagging, None, Some(K)).unwrap();
    fx.tagging
        .add_tagger(&with_list("Birds", K, tagger::WordList::Species))
        .unwrap();
    fx.control.fail_next_prepare();
    fx.open();
    let s = fx.until("the species tagger to stop", |s| {
        s.not_working == [tagger::SPECIES_ID] && !s.running
    });
    assert_eq!(s.failed, 0);
    fx.until("the keyword row", |_| fx.rows() == 1);
    assert_eq!(
        fx.row("robin lake.jpg", K).unwrap().keywords[0].label,
        "lake",
        "the keyword tagger went on"
    );
    assert!(
        fx.tagger_row("robin lake.jpg", tagger::SPECIES_ID, K)
            .is_none()
    );
}

#[test]
fn a_copy_takes_its_twins_rows_with_no_run() {
    let mut fx = Fx::new(&["lake.jpg"]);
    std::fs::create_dir_all(fx.root.join("b")).unwrap();
    std::fs::copy(fx.root.join("lake.jpg"), fx.root.join("b/lake again.jpg")).unwrap();
    fx.choose(None, Some(K));
    fx.open();
    let s = fx.finished();
    assert_eq!((s.total, s.done), (2, 2));
    assert_eq!(fx.control.runs().len(), 1);
    assert_eq!(
        fx.row("lake again.jpg", K).unwrap().keywords[0].label,
        "lake"
    );
}

#[test]
fn a_photo_added_later_is_tagged_and_closing_mid_run_writes_nothing() {
    let mut fx = Fx::new(&["a.jpg"]);
    fx.choose(None, Some(K));
    fx.open();
    fx.finished();
    write_jpeg(&fx.root.join("new photo.jpg"), 200);
    fx.scanner
        .as_ref()
        .unwrap()
        .scan_and_wait(Request::default());
    fx.tagging.runtime().album_changed();
    let s = fx.until("the new photo", |s| s.total == 2 && s.done == 2);
    assert!(!s.running || s.done == 2);

    let mut fx = Fx::new(&["a.jpg", "b.jpg"]);
    fx.control.set_delay(Duration::from_millis(300));
    fx.choose(None, Some(K));
    fx.open();
    fx.until("a run", |_| !fx.control.runs().is_empty());
    fx.tagging.runtime().attach(None);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(fx.rows(), 0);
    assert_eq!(fx.status().total, 0);
}

#[test]
fn reading_the_status_changes_nothing_and_an_earlier_session_counts() {
    let mut fx = Fx::new(&["a.jpg", "b.jpg"]);
    fx.choose(None, Some(K));
    fx.open();
    fx.finished();
    let runs = fx.control.runs().len();
    fx.tagging.runtime().attach(None);
    fx.open();
    let s = fx.until("the counts", |s| s.total == 2);
    assert_eq!(fx.status(), fx.status());
    assert_eq!(s.done, 2);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        fx.control.runs().len(),
        runs,
        "photos tagged before are not looked at again"
    );
    assert_eq!(fx.factory_calls.load(Ordering::Relaxed), 1);
}

#[test]
fn the_runtime_that_will_not_start_stops_every_part() {
    let tmp = tempfile::tempdir().unwrap();
    let data = AppData::open(tmp.path()).unwrap();
    let events = Arc::new(Recorder::default());
    let (release, wait) = std::sync::mpsc::channel();
    let wait = Mutex::new(wait);
    let starts = AtomicUsize::new(0);
    let runtime = Runtime::new(
        Arc::new(move || {
            // Restart clears the old error, but a second immediate failure
            // can set it again before the assertion. Hold that second call.
            if starts.fetch_add(1, Ordering::Relaxed) > 0 {
                let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(5));
            }
            Err(StartError {
                reason: "no library".to_owned(),
                missing: true,
            })
        }),
        data.dir().join("models"),
        1,
        events.clone(),
        Limits::default(),
    );
    let root = tmp.path().join("album");
    write_jpeg(&root.join("a.jpg"), 1);
    let m = fake::catalogue().get(K).unwrap();
    fake::install(&data.dir().join("models"), m);
    install::verify(&install::model_dir(&data.dir().join("models"), m), m, false);
    let album = Album::open(&root, &OpenOptions::default()).unwrap();
    let scanner = Arc::new(Scanner::new(Arc::new(album), ScanEnv::new(events.clone())));
    scanner.scan_and_wait(Request::default());
    runtime.set_active(vec![Active::of(&part_tagger(K), m).unwrap()]);
    runtime.attach(Some(AlbumWork {
        pictures: Arc::new(NamedPictures(Arc::clone(scanner.album()))),
        album: Arc::clone(scanner.album()),
        scanning: Arc::new(|| false),
    }));
    runtime.start();
    let start = Instant::now();
    while runtime.status().problem.is_none() {
        assert!(start.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(10));
    }
    let s = runtime.status();
    assert_eq!(
        s.problem.as_deref(),
        Some("The model runtime would not start: no library")
    );
    assert_eq!(s.not_working, [tagger::KEYWORDS_ID]);
    assert!(s.runtime_missing, "the bar offers the download");
    runtime.restart();
    assert!(!runtime.status().runtime_missing);
    release.send(()).unwrap();
    runtime.shutdown();
    runtime.attach(None);
    drop(runtime);
    scanner.cancel();
    drop(scanner);
}

// ------------------------------------------------------- what's in it --

/// The section of tagger `id`.
fn section<'a>(t: &'a tags::PhotoTags, id: &str) -> &'a tags::TaggerTags {
    t.taggers
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no section {id}: {t:?}"))
}

#[test]
fn photo_tags_follow_the_states_table() {
    use crate::tagging::tags::TagsState;
    let mut fx = Fx::new(&["lake dog.jpg", "fail-cat.jpg"]);
    fx.open();
    let id = fx.id("lake dog.jpg");
    let tags = |fx: &Fx, id| fx.tagging.photo_tags(fx.album(), id).unwrap();
    assert_eq!(tags(&fx, id).state, TagsState::Off);
    fx.tagging.runtime().pause(true);
    fx.choose(Some(D), Some(K));
    let t = tags(&fx, id);
    assert_eq!(t.state, TagsState::Waiting);
    // Each tagger that runs has a section while it waits, in list order.
    let ids: Vec<&str> = t.taggers.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, [tagger::DESCRIBE_ID, tagger::KEYWORDS_ID]);
    let d = section(&t, tagger::DESCRIBE_ID);
    assert_eq!(d.state, TagsState::Waiting);
    assert_eq!(d.name, "Description");
    assert_eq!(d.waiting_for.as_deref(), Some("Fake describer small"));
    assert_eq!(d.description, None);
    fx.tagging.runtime().pause(false);
    fx.finished();
    let t = tags(&fx, id);
    assert_eq!(t.state, TagsState::Done);
    let d = section(&t, tagger::DESCRIBE_ID);
    assert_eq!(d.state, TagsState::Done);
    assert_eq!(d.description.as_deref(), Some("A picture of lake dog."));
    assert_eq!(d.written_by.as_deref(), Some("Fake describer small"));
    assert_eq!(d.objects[0].label, "lake");
    assert_eq!(d.objects[0].count, 2);
    let original_regions = d.regions.as_ref().unwrap();
    assert_eq!(original_regions.len(), 2);
    assert!(d.can_regenerate);
    assert_eq!(d.waiting_for, None);
    let k = section(&t, tagger::KEYWORDS_ID);
    assert_eq!(k.name, "Keywords");
    assert_eq!(k.labels, ["lake", "dog"]);
    assert!(k.can_regenerate);
    let failed = tags(&fx, fx.id("fail-cat.jpg"));
    assert_eq!(failed.state, TagsState::Failed);
    assert_eq!(
        failed
            .taggers
            .iter()
            .find(|s| s.state == TagsState::Failed)
            .and_then(|s| s.error.as_deref()),
        Some("The fake model refused this picture.")
    );

    // Another describe model: the old results stay, waiting for the new one.
    fx.tagging.runtime().pause(true);
    fx.choose(Some("fake-describe-large"), Some(K));
    let t = tags(&fx, id);
    assert_eq!(t.state, TagsState::Waiting);
    let d = section(&t, tagger::DESCRIBE_ID);
    assert_eq!(d.waiting_for.as_deref(), Some("Fake describer large"));
    assert_eq!(d.regions.as_ref(), Some(original_regions));
    assert_eq!(d.description.as_deref(), Some("A picture of lake dog."));
    assert!(
        d.can_regenerate,
        "the active model can replace an older result"
    );

    // Off, with rows from before: done, each tagger's results still shown.
    set_parts(&fx.tagging, None, None).unwrap();
    let t = tags(&fx, id);
    assert_eq!(t.state, TagsState::Done);
    let d = section(&t, tagger::DESCRIBE_ID);
    assert_eq!(d.description.as_deref(), Some("A picture of lake dog."));
    assert!(!d.can_regenerate);
    assert_eq!(section(&t, tagger::KEYWORDS_ID).labels, ["lake", "dog"]);
}

#[test]
fn regenerate_replaces_only_the_sentence_for_the_photo_and_its_copies() {
    let mut fx = Fx::new(&["lake.jpg", "other.jpg"]);
    std::fs::create_dir_all(fx.root.join("b")).unwrap();
    std::fs::copy(fx.root.join("lake.jpg"), fx.root.join("b/lake again.jpg")).unwrap();
    fx.choose(Some(D), Some(K));
    fx.open();
    fx.finished();
    let id = fx.id("lake.jpg");
    let before_k = fx.row("lake.jpg", K).unwrap();
    let before_other = fx.row("other.jpg", D).unwrap();
    // It works while paused.
    fx.tagging.runtime().pause(true);
    let t = fx.tagging.regenerate(fx.album(), id, None).unwrap();
    assert_eq!(
        section(&t, tagger::DESCRIBE_ID).description.as_deref(),
        Some("Another look at lake (1).")
    );
    let d = fx.row("lake.jpg", D).unwrap();
    assert_eq!(d.description.as_deref(), Some("Another look at lake (1)."));
    assert_eq!(d.objects[0].label, "lake", "objects are kept");
    assert_eq!(
        fx.row("lake.jpg", K).unwrap(),
        before_k,
        "keywords are kept"
    );
    assert_eq!(
        fx.row("lake again.jpg", D).unwrap().description.as_deref(),
        Some("Another look at lake (1).")
    );
    assert_eq!(fx.row("other.jpg", D).unwrap(), before_other);
    let t = fx.tagging.regenerate(fx.album(), id, None).unwrap();
    assert_eq!(
        section(&t, tagger::DESCRIBE_ID).description.as_deref(),
        Some("Another look at lake (2).")
    );
    assert!(
        fx.events
            .named("album_changed")
            .iter()
            .any(|v| v["reason"] == "tags")
    );
}

#[test]
fn regenerate_tries_once_more_after_a_lost_model_and_words_its_errors() {
    let mut fx = Fx::new(&["lost-lake.jpg", "b.jpg"]);
    fx.open();
    let lake = fx.id("lost-lake.jpg");
    let e = fx.tagging.regenerate(fx.album(), lake, None).unwrap_err();
    assert_eq!(e.code, ErrorCode::NoDescribeModel);

    fx.tagging.runtime().pause(true);
    fx.choose(Some(D), None);
    let e = fx.tagging.regenerate(fx.album(), lake, None).unwrap_err();
    assert_eq!(e.code, ErrorCode::NotDescribedYet);
    assert_eq!(
        e.message,
        "Fake describer small has not described this photo yet."
    );
    let e = fx
        .tagging
        .regenerate(fx.album(), 999_999, None)
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::PhotoNotFound);

    fx.tagging.runtime().pause(false);
    fx.finished();
    // One loss: the second attempt works.
    fx.control.set_lost(1);
    let t = fx.tagging.regenerate(fx.album(), lake, None).unwrap();
    assert!(
        section(&t, tagger::DESCRIBE_ID)
            .description
            .as_deref()
            .unwrap()
            .starts_with("Another look at lost lake")
    );
    // Two losses: tagging_lost, and the old sentence stays.
    fx.control.set_lost(2);
    let before = fx.row("lost-lake.jpg", D).unwrap().description;
    let e = fx.tagging.regenerate(fx.album(), lake, None).unwrap_err();
    assert_eq!(e.code, ErrorCode::TaggingLost);
    assert_eq!(
        e.message,
        "Fake describer small stopped working. Try again."
    );
    assert_eq!(fx.row("lost-lake.jpg", D).unwrap().description, before);
}

#[test]
fn regenerate_in_a_view_only_album_is_refused() {
    let mut fx = Fx::new(&["a.jpg"]);
    fx.choose(Some(D), None);
    fx.open();
    fx.finished();
    let id = fx.id("a.jpg");
    fx.tagging.runtime().attach(None);
    if let Some(s) = fx.scanner.take() {
        s.cancel();
    }
    let options = OpenOptions {
        view_only: true,
        ..OpenOptions::default()
    };
    let album = Album::open(&fx.root, &options).unwrap();
    let e = fx.tagging.regenerate(&album, id, None).unwrap_err();
    assert_eq!(e.code, ErrorCode::ViewOnly);
    let e = fx
        .tagging
        .rerun(&album, id, tagger::DESCRIBE_ID)
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ViewOnly);
    let t = fx.tagging.photo_tags(&album, id).unwrap();
    assert!(t.taggers.iter().all(|s| !s.can_regenerate));
}

#[test]
fn a_stuck_run_writes_the_thread_off_and_a_new_one_carries_on() {
    let mut fx = Fx::with_limits(
        &["hang-a.jpg", "zebra.jpg"],
        Limits {
            progress_event: Duration::ZERO,
            describe: Duration::from_millis(50),
            stuck: Duration::from_millis(100),
            ..Limits::default()
        },
    );
    fx.control.set_hang(Duration::from_millis(1500));
    fx.choose(Some(D), None);
    fx.open();
    let s = fx.finished();
    assert_eq!((s.total, s.done, s.failed), (2, 1, 1));
    assert!(s.not_working.is_empty(), "one loss does not stop the part");
    assert_eq!(
        fx.row("hang-a.jpg", D).unwrap().error.as_deref(),
        Some("Tagging this photo took too long.")
    );
    assert_eq!(
        fx.factory_calls.load(Ordering::Relaxed),
        2,
        "a new thread with empty slots"
    );
    // The stuck thread returns later and writes nothing.
    let rows = fx.rows();
    std::thread::sleep(Duration::from_millis(1600));
    assert_eq!(fx.rows(), rows);
    assert_eq!(
        fx.row("hang-a.jpg", D).unwrap().error.as_deref(),
        Some("Tagging this photo took too long.")
    );
}

#[test]
fn shutdown_does_not_wait_forever_for_a_stuck_run() {
    let mut fx = Fx::with_limits(
        &["hang-a.jpg"],
        Limits {
            describe: Duration::from_secs(60),
            stuck: Duration::from_millis(100),
            ..Limits::default()
        },
    );
    fx.control.set_hang(Duration::from_millis(2000));
    fx.choose(Some(D), None);
    fx.open();
    fx.until("the run", |_| !fx.control.runs().is_empty());
    let start = Instant::now();
    fx.tagging.shutdown();
    assert!(start.elapsed() < Duration::from_millis(1500));
    // Let the left-behind thread finish before the folder goes.
    std::thread::sleep(Duration::from_millis(2100));
}

// ------------------------------------------------------ search by meaning --

/// Runs `text` in the grid and searches it by meaning; answers the reply
/// and the ids of the whole list.
fn meaning(fx: &Fx, engine: &crate::query::QueryEngine, text: &str) -> (MeaningResult, Vec<i64>) {
    let q = crate::query::Query {
        search: Some(text.to_owned()),
        stack: true,
        ..crate::query::Query::default()
    };
    let r = engine.run(fx.album(), &q, None).unwrap();
    let reply = fx
        .tagging
        .search_meaning(fx.album(), engine, &r.token)
        .unwrap();
    (reply, engine.ids(&r.token, 0, 1000).unwrap())
}

#[test]
fn seaside_finds_the_harbour_photos_best_first() {
    let mut fx = Fx::new(&["harbour dog.jpg", "lake.jpg", "harbour.jpg"]);
    fx.choose(None, Some(K));
    fx.open();
    fx.finished();
    let engine = crate::query::QueryEngine::new();
    let (reply, ids) = meaning(&fx, &engine, "seaside");
    assert_eq!(
        reply,
        MeaningResult {
            state: MeaningState::Ok,
            count: Some(2),
            photos: Some(2),
            meaning_start: Some(0),
        }
    );
    assert_eq!(ids, [fx.id("harbour.jpg"), fx.id("harbour dog.jpg")]);
    assert_eq!(
        serde_json::to_value(reply).unwrap(),
        serde_json::json!({ "state": "ok", "count": 2, "photos": 2, "meaning_start": 0 })
    );

    // Text matches are not repeated.
    let (reply, ids) = meaning(&fx, &engine, "dog");
    assert_eq!(
        ids.iter()
            .filter(|&&i| i == fx.id("harbour dog.jpg"))
            .count(),
        1
    );
    assert_eq!(reply.meaning_start.map_or(ids.len(), |s| s as usize), 1);

    // Too short: no search.
    let (reply, _) = meaning(&fx, &engine, " a 1 2 b ");
    assert_eq!(reply, MeaningResult::nothing(MeaningState::TooShort));
    assert_eq!(
        serde_json::to_value(reply).unwrap(),
        serde_json::json!({ "state": "too_short", "meaning_start": null })
    );
}

#[test]
fn without_a_keywords_model_nothing_is_found_by_meaning() {
    let mut fx = Fx::new(&["harbour.jpg"]);
    fx.choose(Some(D), None);
    fx.open();
    fx.finished();
    let engine = crate::query::QueryEngine::new();
    let (reply, ids) = meaning(&fx, &engine, "seaside");
    assert_eq!(reply, MeaningResult::nothing(MeaningState::Off));
    assert!(ids.is_empty());
}

#[test]
fn the_model_is_loaded_again_after_it_was_unloaded_and_new_vectors_are_found() {
    let mut fx = Fx::new(&["harbour.jpg", "lake.jpg"]);
    fx.choose(None, Some(K));
    fx.open();
    fx.finished();
    let engine = crate::query::QueryEngine::new();
    assert_eq!(meaning(&fx, &engine, "seaside").1, [fx.id("harbour.jpg")]);

    // Unloaded (as after five idle minutes): the search loads it again.
    fx.tagging.runtime().unload(K);
    fx.until("the unload", |_| {
        fx.tagging.runtime().text_embedder(K).is_none()
    });
    assert_eq!(meaning(&fx, &engine, "seaside").1, [fx.id("harbour.jpg")]);

    // A photo tagged after the cache was filled is found.
    write_jpeg(&fx.root.join("harbour night.jpg"), 90);
    fx.scanner
        .as_ref()
        .unwrap()
        .scan_and_wait(Request::default());
    fx.tagging.runtime().album_changed();
    fx.until("the new photo", |s| s.total == 3 && s.done == 3);
    let (reply, ids) = meaning(&fx, &engine, "seaside");
    assert_eq!(reply.count, Some(2));
    assert_eq!(ids, [fx.id("harbour.jpg"), fx.id("harbour night.jpg")]);
}

// ------------------------------------------------- the runtime download --

#[test]
fn the_runtime_downloads_into_the_app_data_folder_and_tagging_starts_again() {
    use crate::tagging::ort_fetch::tests::{LIBRARY, Mode, fake as nuget, leaked, pin, sha};
    let tmp = tempfile::tempdir().unwrap();
    let data = AppData::open(tmp.path()).unwrap();
    let events = Arc::new(Recorder::default());
    let runtime = Runtime::new(
        Arc::new(|| {
            Err(StartError {
                reason: "onnxruntime.dll was not found".to_owned(),
                missing: true,
            })
        }),
        data.dir().join("models"),
        1,
        events.clone(),
        Limits::default(),
    );
    let pin: &'static _ = Box::leak(Box::new(pin(leaked(sha(LIBRARY)))));
    let t = Tagging::new(
        data.clone(),
        fake::catalogue(),
        Arc::new(nuget(Mode::Good)),
        events.clone(),
        runtime,
    )
    .with_runtime_pin(pin);
    t.download_runtime().unwrap();
    let start = Instant::now();
    let last = loop {
        let done = events
            .named("runtime_download_progress")
            .into_iter()
            .find(|e| e["finished"] == true);
        if let Some(e) = done {
            break e;
        }
        assert!(start.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(last["error"], Value::Null);
    assert_eq!(last["received"], last["total"]);
    assert_eq!(
        std::fs::read(t.runtime_dir().join(crate::tagging::onnx::LIBRARY_FILE)).unwrap(),
        LIBRARY
    );
    assert_eq!(t.runtime_dir(), data.dir().join("runtime"));
    t.shutdown();
}

#[test]
fn a_failed_runtime_download_says_why() {
    use crate::tagging::ort_fetch::tests::{LIBRARY, Mode, fake as nuget, leaked, pin, sha};
    let tmp = tempfile::tempdir().unwrap();
    let data = AppData::open(tmp.path()).unwrap();
    let events = Arc::new(Recorder::default());
    let runtime = Runtime::new(
        Arc::new(|| Err("x".to_owned().into())),
        data.dir().join("models"),
        1,
        events.clone(),
        Limits::default(),
    );
    let pin: &'static _ = Box::leak(Box::new(pin(leaked(sha(LIBRARY)))));
    let t = Tagging::new(
        data,
        fake::catalogue(),
        Arc::new(nuget(Mode::Offline)),
        events.clone(),
        runtime,
    )
    .with_runtime_pin(pin);
    t.download_runtime().unwrap();
    let start = Instant::now();
    let last = loop {
        let done = events
            .named("runtime_download_progress")
            .into_iter()
            .find(|e| e["finished"] == true);
        if let Some(e) = done {
            break e;
        }
        assert!(start.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(
        last["error"],
        "Couldn't download the model runtime: Couldn't reach NuGet. Check the internet connection and try again."
    );
    assert!(
        !t.runtime_dir()
            .join(crate::tagging::onnx::LIBRARY_FILE)
            .exists()
    );
    t.shutdown();
}

/// A draft with no options.
fn draft(name: &str, method: Method, model: &str) -> TaggerDraft {
    TaggerDraft {
        name: name.to_owned(),
        method,
        model_id: Some(model.to_owned()),
        options: tagger::TaggerOptions::default(),
    }
}

/// A Match words draft over its own words.
fn own_words(name: &str, model: &str, words: &[&str]) -> TaggerDraft {
    TaggerDraft {
        options: tagger::TaggerOptions {
            words: Some(tagger::WordList::Own),
            own_words: words.iter().map(|w| (*w).to_owned()).collect(),
            ..tagger::TaggerOptions::default()
        },
        ..draft(name, Method::MatchWords, model)
    }
}

/// The list of earlier versions' two built-in parts: every tagger dropped,
/// then "Description" and "Keywords" added (they take the parts' ids).
fn set_parts(t: &Tagging, describe: Option<&str>, keywords: Option<&str>) -> AppResult<TaggerList> {
    for old in t.taggers().taggers {
        t.remove_tagger(&old.id)?;
    }
    if let Some(m) = describe {
        t.add_tagger(&draft(words::DEFAULT_DESCRIBE_NAME, Method::Describe, m))?;
    }
    if let Some(m) = keywords {
        t.add_tagger(&draft(words::DEFAULT_KEYWORDS_NAME, Method::MatchWords, m))?;
    }
    Ok(t.taggers())
}

/// The tagger the upgrade makes for a keywords model.
fn part_tagger(model: &str) -> Tagger {
    let old = tagger::OldChoice {
        keywords: Some(model.to_owned()),
        ..tagger::OldChoice::default()
    };
    tagger::upgrade(&old, &fake::catalogue()).remove(0)
}

/// The field a `tagger_invalid` error names.
fn field(e: &AppError) -> &str {
    assert_eq!(e.code, ErrorCode::TaggerInvalid, "{e:?}");
    e.details
        .as_ref()
        .and_then(|d| d["field"].as_str())
        .unwrap_or_default()
}

// ------------------------------------------------------- custom models --

const BIRDS_REPO: &str = "owlbum-test/birds";
const REV: &str = "0123456789abcdef0123456789abcdef01234567";

/// A custom species model whose files are fake files, as Add would have
/// pinned them.
fn fake_entry() -> hf::Entry {
    let id = hf::model_id(BIRDS_REPO, REV);
    let file = |path: &str| {
        let c = fake::file_content(&id, path);
        hf::EntryFile {
            path: path.to_owned(),
            bytes: c.len() as u64,
            sha256: install::hex(&<sha2::Sha256 as sha2::Digest>::digest(&c)),
        }
    };
    hf::Entry {
        id: id.clone(),
        repo: BIRDS_REPO.to_owned(),
        revision: REV.to_owned(),
        licence: "cc-by-nc-4.0".to_owned(),
        onnx: "onnx/model.onnx".to_owned(),
        files: vec![file("config.json"), file("onnx/model.onnx")],
        labels: 5,
        threshold: 0.25,
        kind: hf::Kind::Classifier,
        text_onnx: None,
        min_cosine: None,
        source: hf::Source::Hub,
    }
}

/// A Species tagger on a custom classifier.
fn species(id: &str) -> TaggerDraft {
    draft(words::DEFAULT_SPECIES_NAME, Method::Classify, id)
}

#[test]
fn a_custom_model_fills_the_species_part_and_its_species_are_keywords() {
    let e = fake_entry();
    let mut fx = Fx::with_custom(&["robin-owl.jpg", "lake.jpg"], std::slice::from_ref(&e));
    let state = fx.tagging.models();
    let info = state.models.iter().find(|m| m.id == e.id).unwrap();
    assert_eq!(info.method, Method::Classify);
    assert_eq!(info.repo, BIRDS_REPO);
    assert_eq!(info.licence, "cc-by-nc-4.0");
    assert_eq!(info.state, InstallState::Absent);
    // A classifier cannot match words.
    let wrong = fx
        .tagging
        .add_tagger(&draft("Birds", Method::MatchWords, &e.id));
    assert_eq!(wrong.unwrap_err().code, ErrorCode::TaggerInvalid);
    // Not downloaded: the tagger is kept but does not run.
    let saved = fx.tagging.add_tagger(&species(&e.id)).unwrap();
    assert_eq!(saved.taggers[0].id, tagger::SPECIES_ID);
    assert!(fx.tagging.runtime().active().is_empty());
    fx.install(&e.id);
    // Any change to the list looks at the models again.
    fx.tagging.pause_tagger(tagger::SPECIES_ID, false).unwrap();
    fx.open();
    fx.finished();
    let row = fx.row("robin-owl.jpg", &e.id).unwrap();
    assert_eq!(row.tagger, tagger::SPECIES_ID);
    assert_eq!(row.tagger_name, "Species");
    let labels: Vec<&str> = row.keywords.iter().map(|k| k.label.as_str()).collect();
    assert_eq!(labels, ["robin", "owl"]);
    assert!(fx.row("lake.jpg", &e.id).unwrap().keywords.is_empty());
    // Search and the keyword filter see them.
    let id = fx.id("robin-owl.jpg");
    let keywords: Vec<String> = fx
        .album()
        .db()
        .read(|c| {
            let mut st = c
                .prepare("SELECT label FROM photo_labels WHERE photo_id = ?1 AND kind = 'keyword'")
                .unwrap();
            Ok(st
                .query_map([id], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect())
        })
        .unwrap();
    assert!(keywords.contains(&"robin".to_owned()), "{keywords:?}");
    assert!(keywords.contains(&"owl".to_owned()), "{keywords:?}");
    let tags = fx.tagging.photo_tags(fx.album(), id).unwrap();
    let species: Vec<&tags::TaggerTags> = tags
        .taggers
        .iter()
        .filter(|s| s.labels == ["robin", "owl"])
        .collect();
    assert_eq!(species.len(), 1, "{tags:?}");
    assert_eq!(tags.state, tags::TagsState::Done);
    // Remove: the files, the entry and the tagger go; the results stay.
    fx.tagging.remove(&e.id).unwrap();
    assert!(fx.tagging.catalogue().get(&e.id).is_none());
    assert!(custom::load(fx.tagging.models_dir()).is_empty());
    assert!(fx.tagging.taggers().taggers.is_empty());
    assert!(fx.row("robin-owl.jpg", &e.id).is_some());
    assert_eq!(
        fx.tagging.remove(&e.id).unwrap_err().code,
        ErrorCode::NoSuchModel
    );
}

/// The service over recorded Hugging Face answers.
fn over_api(fetch: hf::tests::ApiFetch) -> (Tagging, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let data = AppData::open(&tmp.path().join("data")).unwrap();
    let factory: BackendFactory = Arc::new(|| {
        Ok(Box::new(FakeBackend::new(Arc::default()))
            as Box<dyn crate::tagging::backend::TagBackend>)
    });
    let events = Arc::new(Recorder::default());
    let runtime = Runtime::new(
        factory,
        data.dir().join("models"),
        1,
        events.clone(),
        Limits::default(),
    );
    let t = Tagging::new(data, Catalogue::real(), Arc::new(fetch), events, runtime);
    (t, tmp)
}

#[test]
fn search_and_add_pin_a_model_from_hugging_face() {
    use hf::tests::{ApiFetch, BIRD, BIRD_REV};
    let (t, _tmp) = over_api(ApiFetch::bird());
    let found = t.search_models("bird").unwrap();
    assert_eq!(found.models[0].repo, BIRD);
    assert!(!found.models[0].added);
    let info = t.add_model(BIRD, BIRD_REV).unwrap();
    assert_eq!(info.id, "hf-chriamue-bird-species-classifier-c8b21183");
    assert_eq!(info.method, Method::Classify);
    assert_eq!(info.label, BIRD);
    assert_eq!(info.bytes, 33_774_613);
    assert_eq!(info.licence, "mit");
    assert_eq!(info.state, InstallState::Absent);
    let m = t.catalogue().get(&info.id).unwrap();
    assert_eq!(m.family, Family::Classifier);
    assert_eq!(m.revision, BIRD_REV);
    // Kept with its pins, and read again at the next start.
    let stored = custom::load(t.models_dir());
    assert_eq!(stored.len(), 1);
    assert_eq!(
        stored[0].files[2].sha256,
        "09b950b371030de9003824baa66457f2e8fc4f96fe87a34cc4c3b242b2864d8b"
    );
    // Adding it again changes nothing; the search marks it added.
    assert_eq!(t.add_model(BIRD, BIRD_REV).unwrap().id, info.id);
    assert_eq!(custom::load(t.models_dir()).len(), 1);
    assert!(t.search_models("bird").unwrap().models[0].added);
    t.shutdown();
    // The settings database closes before its folder goes.
    drop(t);
}

#[test]
fn a_model_folder_is_added_ready_to_use_and_never_downloaded() {
    use hf::tests::ApiFetch;
    let (t, tmp) = over_api(ApiFetch::default());
    let fixture = |name: &str| {
        std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/tagging/hf_fixtures")
                .join(name),
        )
        .unwrap()
    };
    let folder = tmp.path().join("my birds");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("config.json"), fixture("bird_config.json")).unwrap();
    std::fs::write(
        folder.join("preprocessor_config.json"),
        fixture("bird_preprocessor_config.json"),
    )
    .unwrap();
    std::fs::write(folder.join("model.onnx"), b"weights").unwrap();
    std::fs::write(
        folder.join("README.md"),
        "---
license: cc-by-nc-4.0
---
",
    )
    .unwrap();
    let preview = t.inspect_model_folder(&folder).unwrap();
    assert!(preview.model.local);
    assert_eq!(preview.model.state, InstallState::Absent);
    assert!(custom::load(t.models_dir()).is_empty());
    assert!(!t.models_dir().join(&preview.model.id).exists());
    std::fs::write(folder.join("model.onnx"), b"changed").unwrap();
    assert_eq!(
        t.add_inspected_folder(&folder, &preview.revision)
            .unwrap_err()
            .code,
        ErrorCode::ModelNotUsable
    );
    assert!(custom::load(t.models_dir()).is_empty());
    std::fs::write(folder.join("model.onnx"), b"weights").unwrap();
    let info = t.add_inspected_folder(&folder, &preview.revision).unwrap();
    assert!(info.id.starts_with("local-my-birds-"), "{}", info.id);
    assert!(info.local);
    assert_eq!(info.method, Method::Classify);
    assert_eq!(info.label, "my birds");
    assert_eq!(info.licence, "cc-by-nc-4.0");
    assert_eq!(info.state, InstallState::Ok, "hashed while copied");
    assert_eq!(custom::load(t.models_dir()).len(), 1);
    // The same folder again answers the same model.
    assert_eq!(t.add_folder(&folder).unwrap().id, info.id);
    assert_eq!(custom::load(t.models_dir()).len(), 1);
    let e = t.download(&info.id).unwrap_err();
    assert_eq!(e.code, ErrorCode::ModelNotUsable);
    assert_eq!(e.message, words::LOCAL_ADD_AGAIN);
    let e = t.add_folder(&tmp.path().join("missing")).unwrap_err();
    assert_eq!(e.code, ErrorCode::ModelNotUsable);
    t.shutdown();
    drop(t);
}

#[test]
fn search_and_add_failures_have_their_codes() {
    use hf::tests::{ApiFetch, BIRD, BIRD_REV};
    let (t, _tmp) = over_api(ApiFetch {
        offline: true,
        ..ApiFetch::default()
    });
    let e = t.search_models("bird").unwrap_err();
    assert_eq!(e.code, ErrorCode::HfSearchFailed);
    assert_eq!(e.message, words::UNREACHABLE);
    let e = t.add_model(BIRD, BIRD_REV).unwrap_err();
    assert_eq!(e.code, ErrorCode::ModelNotUsable);
    let e = t.add_model("../../x", BIRD_REV).unwrap_err();
    assert_eq!(e.message, words::BAD_REPO);
    assert!(
        t.models()
            .models
            .iter()
            .all(|m| m.method != Method::Classify)
    );
    t.shutdown();
    drop(t);
}

// ------------------------------------------------------------ taggers --

#[test]
fn two_taggers_share_one_model_and_own_words_are_matched() {
    let mut fx = Fx::new(&["lake dog.jpg", "harbour boats.jpg"]);
    fx.choose(None, Some(K));
    let water = fx
        .tagging
        .add_tagger(&own_words("Water", K, &["lake", "river"]))
        .unwrap()
        .taggers[1]
        .id
        .clone();
    fx.open();
    let s = fx.finished();
    assert_eq!((s.total, s.done, s.failed), (2, 2, 0));
    assert_eq!(fx.control.loads(), [K], "one model, loaded once");
    let k = fx
        .tagger_row("lake dog.jpg", tagger::KEYWORDS_ID, K)
        .unwrap();
    let labels = |r: &store::TagRow| {
        r.keywords
            .iter()
            .map(|k| k.label.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(labels(&k), ["lake", "dog"]);
    let w = fx.tagger_row("lake dog.jpg", &water, K).unwrap();
    assert_eq!(labels(&w), ["lake"]);
    assert_eq!(w.tagger_name, "Water");
    assert!(labels(&fx.tagger_row("harbour boats.jpg", &water, K).unwrap()).is_empty());
    // Each label row names its tagger; the details panel shows it once.
    let id = fx.id("lake dog.jpg");
    let rows: Vec<(String, String)> = fx
        .album()
        .db()
        .read(|c| {
            let mut st = c
                .prepare(
                    "SELECT label, tagger FROM photo_labels
                      WHERE photo_id = ?1 AND kind = 'keyword' AND tagger <> 'colour'
                      ORDER BY label, tagger",
                )
                .unwrap();
            Ok(st
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect())
        })
        .unwrap();
    let mut want = vec![
        ("dog".to_owned(), "keywords".to_owned()),
        ("lake".to_owned(), "keywords".to_owned()),
        ("lake".to_owned(), water.clone()),
    ];
    want.sort();
    assert_eq!(rows, want);
    let tags = fx.tagging.photo_tags(fx.album(), id).unwrap();
    assert_eq!(section(&tags, tagger::KEYWORDS_ID).labels, ["lake", "dog"]);
    assert_eq!(section(&tags, &water).name, "Water");
    assert_eq!(section(&tags, &water).labels, ["lake"]);

    // Renaming needs no album rewrite; removing keeps the results.
    let list = fx
        .tagging
        .update_tagger(&water, &own_words("Lakes", K, &["lake", "river"]))
        .unwrap();
    assert_eq!(list.taggers[1].name, "Lakes");
    let tags = fx.tagging.photo_tags(fx.album(), id).unwrap();
    assert_eq!(section(&tags, &water).name, "Lakes", "this computer's name");
    fx.tagging.remove_tagger(&water).unwrap();
    assert!(fx.tagger_row("lake dog.jpg", &water, K).is_some());
    // A tagger this computer no longer has keeps its section, after the
    // list's, under the name stored with its results.
    let tags = fx.tagging.photo_tags(fx.album(), id).unwrap();
    assert_eq!(tags.taggers.last().unwrap().id, water);
    assert_eq!(section(&tags, &water).name, "Water");
}

#[test]
fn a_change_of_options_tags_again_and_the_old_result_stays_until_then() {
    // Issue 289: rows keep the hash of the options they were made with.
    let mut fx = Fx::new(&["lake dog.jpg", "harbour boats.jpg"]);
    fx.install(K);
    let water = fx
        .tagging
        .add_tagger(&own_words("Water", K, &["lake", "river"]))
        .unwrap()
        .taggers[0]
        .id
        .clone();
    fx.open();
    let s = fx.finished();
    assert_eq!((s.total, s.done, s.failed), (2, 2, 0));
    let labels = |fx: &Fx| {
        let mut l: Vec<String> = fx
            .tagger_row("lake dog.jpg", &water, K)
            .unwrap()
            .keywords
            .into_iter()
            .map(|k| k.label)
            .collect();
        l.sort();
        l
    };
    let made = |fx: &Fx| fx.tagger_row("lake dog.jpg", &water, K).unwrap().made_at;
    assert_eq!(labels(&fx), ["lake"]);
    let first = made(&fx);

    // A new name, a pause and a move change no option: nothing again.
    fx.tagging
        .update_tagger(&water, &own_words("Lakes", K, &["lake", "river"]))
        .unwrap();
    fx.tagging.pause_tagger(&water, true).unwrap();
    fx.tagging.pause_tagger(&water, false).unwrap();
    fx.tagging.move_tagger(&water, 0).unwrap();
    let s = fx.finished();
    assert_eq!((s.total, s.done), (2, 2));
    assert_eq!(made(&fx), first);

    // A new own word: both photos need work at once, and the old result
    // is shown until the new run replaces it.
    fx.tagging.runtime().pause(true);
    fx.tagging
        .update_tagger(&water, &own_words("Lakes", K, &["lake", "river", "dog"]))
        .unwrap();
    let s = fx.until("the counts read again", |s| s.total == 2 && s.done == 0);
    assert_eq!(s.failed, 0);
    assert_eq!(labels(&fx), ["lake"], "the old result stays");
    fx.tagging.runtime().pause(false);
    let s = fx.finished();
    assert_eq!((s.total, s.done), (2, 2));
    assert_eq!(labels(&fx), ["dog", "lake"]);
    assert!(made(&fx) > first);
    let hashes: Vec<Option<String>> = fx
        .album()
        .db()
        .read(|c| {
            let mut st = c
                .prepare("SELECT DISTINCT options_hash FROM tags WHERE tagger = ?1")
                .unwrap();
            Ok(st
                .query_map([&water], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect())
        })
        .unwrap();
    assert_eq!(hashes.len(), 1, "every row has the new hash: {hashes:?}");
    assert!(hashes[0].is_some());
}

// ------------------------------------------------------------ upgrade --

/// Writes earlier versions' part settings straight into `app.sqlite`, and
/// drops the tagger list, as a computer that never ran this version.
fn old_settings(
    data: &Path,
    describe: Option<&str>,
    keywords: Option<&str>,
    species: Option<&str>,
) {
    let conn = rusqlite::Connection::open(data.join("app.sqlite")).unwrap();
    conn.execute(
        "DELETE FROM settings WHERE key IN ('tagging.taggers', 'tagging.meaning')",
        [],
    )
    .unwrap();
    for (key, value) in [
        ("tagging.describe", describe),
        ("tagging.keywords", keywords),
        ("tagging.species", species),
    ] {
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            rusqlite::params![key, serde_json::to_string(&value).unwrap()],
        )
        .unwrap();
    }
}

impl Fx {
    fn data_dir(&self) -> std::path::PathBuf {
        self.root.parent().unwrap().join("data")
    }

    /// Owlbum starts again: the album closes, and a new service is made
    /// over the same app data folder and fake backend.
    fn restart(&mut self) {
        self.tagging.shutdown();
        self.tagging.runtime().attach(None);
        if let Some(s) = self.scanner.take() {
            s.cancel();
        }
        let data = AppData::open(&self.data_dir()).unwrap();
        let control = Arc::clone(&self.control);
        let calls = Arc::clone(&self.factory_calls);
        let factory: BackendFactory = Arc::new(move || {
            calls.fetch_add(1, Ordering::Relaxed);
            Ok(Box::new(FakeBackend::new(Arc::clone(&control)))
                as Box<dyn crate::tagging::backend::TagBackend>)
        });
        let runtime = Runtime::new(
            factory,
            data.dir().join("models"),
            1,
            self.events.clone(),
            Limits {
                progress_event: Duration::ZERO,
                ..Limits::default()
            },
        );
        self.tagging = Tagging::new(
            data,
            fake::catalogue(),
            self.fetch.clone(),
            self.events.clone(),
            runtime,
        )
        .with_stall(crate::tagging::download::STALL);
    }
}

#[test]
fn the_old_part_settings_become_the_default_taggers_once() {
    let mut fx = Fx::new(&[]);
    fx.install(D);
    fx.install(K);
    old_settings(&fx.data_dir(), Some(D), Some(K), Some("hf-gone-00000000"));
    fx.restart();
    let list = fx.tagging.taggers();
    let got: Vec<(&str, &str, Method, Option<&str>)> = list
        .taggers
        .iter()
        .map(|t| {
            (
                t.id.as_str(),
                t.name.as_str(),
                t.method,
                t.model_id.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("describe", "Description", Method::Describe, Some(D)),
            ("keywords", "Keywords", Method::MatchWords, Some(K)),
        ],
        "a removed model gives no tagger"
    );
    assert_eq!(list.meaning.as_deref(), Some(tagger::KEYWORDS_ID));
    let active: Vec<String> = fx
        .tagging
        .runtime()
        .active()
        .into_iter()
        .map(|a| a.id)
        .collect();
    assert_eq!(active, ["describe", "keywords"]);

    // Saved: an emptied list is not made again from the old settings.
    set_parts(&fx.tagging, None, None).unwrap();
    fx.restart();
    assert!(fx.tagging.taggers().taggers.is_empty());
}

/// Puts an album back the way version 2 kept it: `tags.part`, and
/// `photo_labels` with no tagger, no EXIF overrides table (version 3) and
/// no photo info fields (version 7) and no boxes (version 9).
const TO_VERSION_2: &str = "
CREATE TABLE tags_v2 (
  photo_id    INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  part        TEXT NOT NULL,
  model_id    TEXT NOT NULL,
  status      TEXT NOT NULL,
  description TEXT,
  objects     TEXT,
  keywords    TEXT,
  error       TEXT,
  made_at     INTEGER NOT NULL,
  PRIMARY KEY (photo_id, model_id)
) WITHOUT ROWID;
INSERT INTO tags_v2 SELECT photo_id, tagger, model_id, status, description, objects, keywords,
                           error, made_at FROM tags;
DROP TABLE tags;
ALTER TABLE tags_v2 RENAME TO tags;
CREATE TABLE photo_labels_v2 (
  kind     TEXT NOT NULL,
  label    TEXT NOT NULL,
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  PRIMARY KEY (kind, label, photo_id)
) WITHOUT ROWID;
INSERT OR IGNORE INTO photo_labels_v2 SELECT kind, label, photo_id FROM photo_labels;
DROP TABLE photo_labels;
ALTER TABLE photo_labels_v2 RENAME TO photo_labels;
DROP TABLE face_vectors;
DROP TABLE face_refusals;
DROP TABLE regions;
DROP TABLE photo_exif_overrides;
DROP TABLE field_values;
DROP TABLE fields;
ALTER TABLE photos DROP COLUMN title;
ALTER TABLE photos DROP COLUMN xmp_key;
ALTER TABLE photos DROP COLUMN xmp_hash;
ALTER TABLE photos DROP COLUMN sidecar_stamp;
ALTER TABLE photos DROP COLUMN sidecar_hash;
PRAGMA user_version = 2;
";

#[test]
fn an_album_and_settings_of_version_2_keep_their_results_until_tagged_again() {
    // Issue 305: rows made before the options hash are not current, so the
    // photos count as not tagged, but their results stay shown.
    let mut fx = Fx::new(&["lake dog.jpg", "harbour.jpg"]);
    fx.choose(Some(D), Some(K));
    fx.open();
    fx.finished();
    let runs = fx.control.runs().len();
    assert_eq!(runs, 4);
    // As version 2 left them: the album, and the three part settings.
    fx.album()
        .db()
        .write(|tx| tx.execute_batch(TO_VERSION_2).map_err(AppError::internal))
        .unwrap();
    old_settings(&fx.data_dir(), Some(D), Some(K), None);
    fx.restart();
    // Without Start tagging, so the counts can be seen before a new run.
    fx.open_idle();
    let s = fx.until("the counts", |s| s.total == 2 && s.done == 0);
    assert_eq!(s.failed, 0);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        fx.control.runs().len(),
        runs,
        "nothing runs before Start tagging"
    );
    let version: i64 = fx
        .album()
        .db()
        .read(|c| {
            Ok(c.query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap())
        })
        .unwrap();
    assert_eq!(version, 10, "version 2 runs through every later one to 10");
    let id = fx.id("lake dog.jpg");
    let t = fx.tagging.photo_tags(fx.album(), id).unwrap();
    let d = section(&t, tagger::DESCRIBE_ID);
    assert_eq!(d.description.as_deref(), Some("A picture of lake dog."));
    assert!(d.can_regenerate);
    assert_eq!(section(&t, tagger::KEYWORDS_ID).labels, ["lake", "dog"]);
    let labels: Vec<(String, String, String)> = fx
        .album()
        .db()
        .read(|c| {
            let mut st = c
                .prepare(
                    "SELECT kind, label, tagger FROM photo_labels
                      WHERE photo_id = ?1 AND tagger <> 'colour' ORDER BY kind, label",
                )
                .unwrap();
            Ok(st
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect())
        })
        .unwrap();
    let want: Vec<(String, String, String)> = [
        ("keyword", "dog", "keywords"),
        ("keyword", "lake", "keywords"),
        ("object", "lake", "describe"),
    ]
    .iter()
    .map(|(a, b, c)| ((*a).to_owned(), (*b).to_owned(), (*c).to_owned()))
    .collect();
    assert_eq!(labels, want);
    // Search by meaning still finds the harbour.
    let engine = crate::query::QueryEngine::new();
    assert_eq!(meaning(&fx, &engine, "seaside").1, [fx.id("harbour.jpg")]);
    // Start tagging tags both photos again with the taggers' options.
    fx.tagging.runtime().start();
    let s = fx.finished();
    assert_eq!((s.done, s.failed), (2, 0));
    assert_eq!(
        fx.control.runs().len(),
        runs * 2,
        "both photos are tagged again"
    );
}

#[test]
fn a_change_to_the_list_lets_a_stopped_tagger_pick_its_photos_up() {
    let mut fx = Fx::new(&["a.jpg"]);
    fx.control.fail_next_load();
    fx.choose(Some(D), None);
    fx.open();
    fx.until("the tagger to stop", |s| {
        s.not_working == [tagger::DESCRIBE_ID]
    });
    // Not Try again: any change to the list clears the set and the queue.
    fx.tagging.pause_tagger(tagger::DESCRIBE_ID, false).unwrap();
    assert_eq!(fx.finished().done, 1);
}

// ------------------------------------------------------ local program --

/// A Local program draft that POSTs to `url`.
fn program_draft(name: &str, url: &str) -> TaggerDraft {
    TaggerDraft {
        name: name.to_owned(),
        method: Method::LocalProgram,
        model_id: None,
        options: tagger::TaggerOptions {
            program: Some(local::Program::Endpoint {
                url: url.to_owned(),
                body: None,
            }),
            ..tagger::TaggerOptions::default()
        },
    }
}

#[test]
fn a_local_program_tags_every_photo_without_the_model_runtime() {
    let server = local::test_server::Server::start(local::test_server::ok(
        r#"{"text": "A test photo.", "labels": ["Fixture", {"label": "fixture", "score": 0.9, "box": {"x": 0.1, "y": 0.2, "w": 0.3, "h": 0.4}},
            {"label": "fixture", "box": {"x": 0.8, "y": 0.5, "w": 0.3, "h": 0.4}},
            {"label": "fixture", "box": {"x": 0.8, "y": 0.5, "w": -0.3, "h": 0.4}},
            {"label": "low", "score": 0.1, "box": {"x": 0.1, "y": 0.2, "w": 0.3, "h": 0.4}}]}"#,
    ));
    let mut fx = Fx::new(&["a.jpg", "b.jpg"]);
    let mut d = program_draft("Mine", &server.url);
    d.options.threshold = Some(0.5);
    let list = fx.tagging.add_tagger(&d).unwrap();
    let t = &list.taggers[0];
    assert_eq!(
        (t.method, t.model_id.as_deref()),
        (Method::LocalProgram, None)
    );
    let id = t.id.clone();
    assert!(id.starts_with("t-"));
    fx.open();
    let s = fx.finished();
    assert_eq!((s.total, s.done, s.failed), (2, 2, 0));
    let row = fx.tagger_row("a.jpg", &id, local::MODEL.id).unwrap();
    assert_eq!(row.status, store::Status::Done);
    assert_eq!(row.tagger_name, "Mine");
    assert_eq!(row.description.as_deref(), Some("A test photo."));
    let labels: Vec<_> = row.keywords.iter().map(|k| k.label.as_str()).collect();
    assert_eq!(labels, ["fixture"], "the threshold keeps the label at 1");
    let shown = fx.tagging.photo_tags(fx.album(), fx.id("a.jpg")).unwrap();
    let section = shown.taggers.iter().find(|s| s.id == id).unwrap();
    assert_eq!(section.name, "Mine");
    assert_eq!(section.description.as_deref(), Some("A test photo."));
    assert_eq!(section.written_by.as_deref(), Some("Local program"));
    assert_eq!(section.labels, ["fixture"]);
    assert_eq!(section.objects[0].count, 2);
    let regions = section.regions.as_ref().unwrap();
    assert_eq!(regions.len(), 2);
    assert_eq!(regions[0].score, Some(0.9));
    assert_eq!(regions[1].score, None);
    assert!((regions[1].w - 0.2).abs() < 1e-6);
    assert_eq!(server.hits(), 2);
    assert_eq!(
        fx.factory_calls.load(Ordering::Relaxed),
        0,
        "no model runtime is started for a Local program"
    );
}

#[test]
fn a_failing_local_program_stops_after_three_losses() {
    let server = local::test_server::Server::start(|_, _| (500, Vec::new(), "no model".to_owned()));
    let mut fx = Fx::new(&["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"]);
    let list = fx
        .tagging
        .add_tagger(&program_draft("Mine", &server.url))
        .unwrap();
    let id = list.taggers[0].id.clone();
    fx.open();
    let s = fx.until("the tagger to stop", |s| {
        s.not_working.contains(&id) && !s.running && s.failed == 3
    });
    assert_eq!(s.failed, 3, "{s:?}");
    assert_eq!(server.hits(), 3, "nothing is sent after the third loss");
    let row = fx.tagger_row("a.jpg", &id, local::MODEL.id).unwrap();
    assert_eq!(row.status, store::Status::Failed);
    assert_eq!(
        row.error.as_deref(),
        Some(words::endpoint_status(500, "no model").as_str())
    );
}

#[test]
fn a_local_program_runs_beside_models_when_the_model_runtime_will_not_start() {
    let tmp = tempfile::tempdir().unwrap();
    let data = AppData::open(tmp.path()).unwrap();
    let events = Arc::new(Recorder::default());
    let runtime = Runtime::new(
        Arc::new(|| {
            Err(StartError {
                reason: "no library".to_owned(),
                missing: true,
            })
        }),
        data.dir().join("models"),
        1,
        events.clone(),
        Limits::default(),
    );
    let server = local::test_server::Server::start(local::test_server::ok(r#"{"text": "Seen."}"#));
    let root = tmp.path().join("album");
    write_jpeg(&root.join("a.jpg"), 1);
    let m = fake::catalogue().get(K).unwrap();
    fake::install(&data.dir().join("models"), m);
    install::verify(&install::model_dir(&data.dir().join("models"), m), m, false);
    let album = Album::open(&root, &OpenOptions::default()).unwrap();
    let scanner = Arc::new(Scanner::new(Arc::new(album), ScanEnv::new(events.clone())));
    scanner.scan_and_wait(Request::default());
    let program = Tagger {
        id: "t-000000000001".into(),
        name: "Mine".into(),
        method: Method::LocalProgram,
        model_id: None,
        options: program_draft("Mine", &server.url).options,
        paused: false,
    };
    runtime.set_active(vec![
        Active::of(&part_tagger(K), m).unwrap(),
        Active::program(&program).unwrap(),
    ]);
    runtime.attach(Some(AlbumWork {
        pictures: Arc::new(NamedPictures(Arc::clone(scanner.album()))),
        album: Arc::clone(scanner.album()),
        scanning: Arc::new(|| false),
    }));
    runtime.start();
    let start = Instant::now();
    while server.hits() == 0 {
        assert!(start.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(10));
    }
    let s = runtime.status();
    assert_eq!(
        s.not_working,
        [tagger::KEYWORDS_ID],
        "only the model's tagger"
    );
    assert_eq!(s.problem, None, "the Local program keeps running");
    assert!(s.runtime_missing, "the bar still offers the download");
    // With no model tagger left, there is nothing to download for.
    runtime.set_active(vec![Active::program(&program).unwrap()]);
    assert!(!runtime.status().runtime_missing);
    runtime.shutdown();
    runtime.attach(None);
    drop(runtime);
    scanner.cancel();
    drop(scanner);
}

#[test]
fn test_on_this_photo_answers_the_reply_or_the_error_and_writes_nothing() {
    let good = local::test_server::Server::start(local::test_server::ok(
        r#"{"text": "A test photo.", "labels": ["one", "two"]}"#,
    ));
    let bad = local::test_server::Server::start(local::test_server::ok("not json"));
    let mut fx = Fx::new(&["a.jpg"]);
    let mut d = program_draft("", &good.url);
    assert_eq!(
        fx.tagging.test_program(1, &d).unwrap_err().code,
        ErrorCode::PhotoNotFound,
        "no album open"
    );
    fx.open();
    let id = fx.id("a.jpg");
    d.options.max_labels = Some(1);
    let reply = fx.tagging.test_program(id, &d).unwrap();
    assert_eq!(reply.text.as_deref(), Some("A test photo."));
    assert_eq!(reply.labels.len(), 1);
    let e = fx
        .tagging
        .test_program(id, &program_draft("", &bad.url))
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ProgramFailed);
    assert_eq!(e.message, words::REPLY_NOT_JSON);
    let far = fx
        .tagging
        .test_program(id, &program_draft("", "http://example.com/tag"))
        .unwrap_err();
    assert_eq!(field(&far), "program");
    assert_eq!(fx.rows(), 0, "a test writes no row");
    assert!(fx.tagging.tagger_list().is_empty(), "nor a tagger");
}

#[test]
fn the_album_s_pictures_give_a_program_the_photo_s_own_file() {
    let mut fx = Fx::new(&["sub/a b.jpg"]);
    fx.open();
    let app = AppData::open(&fx._tmp.path().join("thumbs-data")).unwrap();
    let pictures = crate::tagging::runtime::ThumbPictures {
        album: Arc::clone(fx.album()),
        thumbs: crate::thumbs::Thumbs::open(app).unwrap(),
    };
    let id = fx.id("a b.jpg");
    let path = pictures.path(id).unwrap();
    assert_eq!(path, fx.root.join("sub").join("a b.jpg"));
    assert!(path.is_absolute());
    assert!(
        !path.to_string_lossy().starts_with(r"\\?\"),
        "a plain path a program can open: {path:?}"
    );
    assert!(matches!(pictures.picture(id), Picture::Ready(..)));
    assert_eq!(pictures.path(id + 1000), None);
}

#[test]
fn a_local_program_is_told_the_photo_s_title() {
    let server = local::test_server::Server::start(local::test_server::ok(r#"{"text": "Seen."}"#));
    let mut fx = Fx::new(&["a.jpg", "b.jpg"]);
    let mut d = program_draft("Describe", &server.url);
    d.options.program = Some(local::Program::Endpoint {
        url: server.url.clone(),
        body: Some(r#"{"prompt": "This is {title}. Describe it.", "images": ["{image}"]}"#.into()),
    });
    fx.tagging.add_tagger(&d).unwrap();
    fx.open_idle();
    let patch: crate::info::typed::InfoPatch =
        serde_json::from_value(serde_json::json!({ "title": "a bald eagle" })).unwrap();
    crate::info::typed::set_info(fx.album(), vec![fx.id("a.jpg")], patch).unwrap();
    fx.tagging.runtime().start();
    assert_eq!(fx.finished().done, 2);
    let mut prompts: Vec<String> = server
        .seen
        .lock()
        .unwrap()
        .iter()
        .map(|(_, body)| {
            let v: serde_json::Value = serde_json::from_str(body).unwrap();
            v["prompt"].as_str().unwrap().to_owned()
        })
        .collect();
    prompts.sort();
    // A photo with no title gets an empty one.
    assert_eq!(
        prompts,
        [
            "This is . Describe it.",
            "This is a bald eagle. Describe it."
        ]
    );
}

#[test]
fn model_preview_does_not_register_or_download_a_model() {
    use hf::tests::{ApiFetch, BIRD, BIRD_REV};
    let (t, _tmp) = over_api(ApiFetch::bird());
    let before = t.models().models;
    let preview = t
        .inspect_model(&format!("https://hf.co/{BIRD}/tree/{BIRD_REV}"))
        .unwrap();
    assert_eq!(preview.model.method, Method::Classify);
    assert_eq!(preview.revision, BIRD_REV);
    assert_eq!(t.models().models, before);
    assert!(custom::load(t.models_dir()).is_empty());
    assert!(t.models().downloading.is_none());
    t.shutdown();
    drop(t);
}

#[test]
fn explicit_keyword_regeneration_forces_a_run_and_replaces_every_copy() {
    let mut fx = Fx::new(&["lake.jpg", "other.jpg"]);
    std::fs::create_dir_all(fx.root.join("b")).unwrap();
    std::fs::copy(fx.root.join("lake.jpg"), fx.root.join("b/copy.jpg")).unwrap();
    fx.choose(Some(D), Some(K));
    fx.open();
    fx.finished();
    fx.tagging.runtime().pause(true);
    let id = fx.id("lake.jpg");
    let copy = fx.id("copy.jpg");
    let description = fx.row("lake.jpg", D).unwrap();
    let other = fx.row("other.jpg", K).unwrap();
    fx.album().db().write(move |tx| {
        tx.execute("UPDATE tags SET keywords = '[{\"label\":\"old\",\"score\":1.0}]' WHERE photo_id IN (?1, ?2) AND model_id = ?3", rusqlite::params![id, copy, K]).unwrap();
        Ok(())
    }).unwrap();
    let runs = fx.control.runs().len();
    let reply = fx
        .tagging
        .regenerate(fx.album(), id, Some(tagger::KEYWORDS_ID))
        .unwrap();
    assert_eq!(fx.control.runs().len(), runs + 1);
    let keywords = section(&reply, tagger::KEYWORDS_ID);
    assert_eq!(keywords.labels, ["lake"]);
    assert_eq!(keywords.written_by.as_deref(), Some("Fake keywords small"));
    assert!(keywords.can_regenerate);
    assert_eq!(
        fx.row("copy.jpg", K).unwrap().keywords,
        fx.row("lake.jpg", K).unwrap().keywords
    );
    assert_eq!(fx.row("lake.jpg", D).unwrap(), description);
    assert_eq!(fx.row("other.jpg", K).unwrap(), other);
}

#[test]
fn testing_a_model_before_start_runs_only_the_selected_photo() {
    let mut fx = Fx::new(&["lake.jpg", "other.jpg"]);
    fx.choose(None, Some(K));
    fx.open_idle();
    fx.tagging.runtime().pause(true);
    let reply = fx
        .tagging
        .rerun(fx.album(), fx.id("lake.jpg"), tagger::KEYWORDS_ID)
        .unwrap();
    assert_eq!(section(&reply, tagger::KEYWORDS_ID).labels, ["lake"]);
    assert!(fx.row("other.jpg", K).is_none());
    assert!(!fx.status().started);
}

#[test]
fn a_failed_forced_run_preserves_the_previous_result() {
    let mut fx = Fx::new(&["lost-lake.jpg"]);
    fx.choose(None, Some(K));
    fx.open();
    fx.finished();
    fx.tagging.runtime().pause(true);
    let old = fx.row("lost-lake.jpg", K).unwrap();
    fx.control.set_lost(2);
    assert!(
        fx.tagging
            .rerun(fx.album(), fx.id("lost-lake.jpg"), tagger::KEYWORDS_ID)
            .is_err()
    );
    assert_eq!(fx.row("lost-lake.jpg", K).unwrap(), old);
}

#[test]
fn a_forced_description_run_keeps_its_objects_and_boxes() {
    let mut fx = Fx::new(&["lake.jpg"]);
    fx.choose(Some(D), None);
    fx.open_idle();
    let id = fx.id("lake.jpg");
    let reply = fx
        .tagging
        .rerun(fx.album(), id, tagger::DESCRIBE_ID)
        .unwrap();
    assert_eq!(section(&reply, tagger::DESCRIBE_ID).objects[0].count, 2);
    let boxes = fx
        .album()
        .db()
        .read(|c| crate::regions::found(c, id, (tagger::DESCRIBE_ID, D)))
        .unwrap();
    assert_eq!(boxes.len(), 2);
    assert!(!fx.status().started);
}

/// Issue 330: the part Look closer gave a label from is kept beside it, for
/// the copies too, adds to no object count, and goes when a run without
/// Look closer takes the result's place.
#[test]
fn look_closer_keeps_the_part_that_gave_a_label() {
    let e = fake_entry();
    let mut fx = Fx::with_custom(&["robin-owl.jpg", "lake.jpg"], std::slice::from_ref(&e));
    std::fs::copy(
        fx.root.join("robin-owl.jpg"),
        fx.root.join("robin-owl copy.jpg"),
    )
    .unwrap();
    fx.install(&e.id);
    let mut t = species(&e.id);
    t.options.look_closer = true;
    fx.tagging.add_tagger(&t).unwrap();
    fx.open();
    fx.finished();
    let shown = |fx: &Fx, name: &str| {
        let tags = fx.tagging.photo_tags(fx.album(), fx.id(name)).unwrap();
        section(&tags, tagger::SPECIES_ID).clone()
    };
    let photo = shown(&fx, "robin-owl.jpg");
    assert_eq!(photo.labels, ["robin", "owl"]);
    assert!(photo.objects.is_empty());
    let copy = shown(&fx, "robin-owl copy.jpg");
    assert_eq!(copy.labels, photo.labels);
    for s in [&photo, &copy] {
        let [r] = s.regions.as_deref().unwrap() else {
            panic!("one part: {s:?}");
        };
        assert_eq!((r.label.as_str(), r.part), ("robin", true));
        assert_eq!((r.x, r.y, r.w, r.h), (0.5, 0.0, 0.5, 0.75));
    }
    // A part is not an object: it cannot be renamed or removed.
    let region = photo.regions.as_ref().unwrap()[0].clone();
    let change = crate::regions::corrections::BoxChange::Remove;
    let id = fx.id("robin-owl.jpg");
    assert!(crate::regions::corrections::change(fx.album(), id, Some(region), change).is_err());

    let id = fx.tagging.taggers().taggers[0].id.clone();
    t.options.look_closer = false;
    fx.tagging.update_tagger(&id, &t).unwrap();
    fx.until("the run without Look closer", |_| {
        let s = shown(&fx, "robin-owl.jpg");
        s.regions.is_none() && s.labels == ["robin", "owl"]
    });
}

#[test]
fn a_classifier_can_be_tested_before_start_and_keeps_its_provenance() {
    let e = fake_entry();
    let mut fx = Fx::with_custom(&["robin-owl.jpg", "lake.jpg"], std::slice::from_ref(&e));
    fx.install(&e.id);
    fx.tagging.add_tagger(&species(&e.id)).unwrap();
    fx.open_idle();
    let reply = fx
        .tagging
        .rerun(fx.album(), fx.id("robin-owl.jpg"), tagger::SPECIES_ID)
        .unwrap();
    let shown = section(&reply, tagger::SPECIES_ID);
    assert_eq!(shown.labels, ["robin", "owl"]);
    assert_eq!(shown.written_by.as_deref(), Some(BIRDS_REPO));
    assert!(fx.row("lake.jpg", &e.id).is_none());
    assert!(!fx.status().started);
}

#[test]
fn a_detector_preview_and_forced_run_have_objects_boxes_and_no_caption() {
    let mut e = fake_entry();
    e.kind = hf::Kind::Detector;
    e.threshold = 0.5;
    let content = fake::file_content(&e.id, hf::PREPROCESSOR);
    e.files.push(hf::EntryFile {
        path: hf::PREPROCESSOR.into(),
        bytes: content.len() as u64,
        sha256: install::hex(&<sha2::Sha256 as sha2::Digest>::digest(&content)),
    });
    let mut fx = Fx::with_custom(&["dog.jpg", "cat.jpg"], std::slice::from_ref(&e));
    fx.install(&e.id);
    let added = fx
        .tagging
        .add_tagger(&draft("Objects", Method::Detect, &e.id))
        .unwrap();
    let tagger = &added.taggers[0].id;
    fx.open_idle();
    let id = fx.id("dog.jpg");
    let reply = fx.tagging.rerun(fx.album(), id, tagger).unwrap();
    let shown = section(&reply, tagger);
    assert!(shown.description.is_none());
    assert!(shown.labels.is_empty());
    assert_eq!(
        shown.objects,
        [crate::tagging::results::ObjectCount {
            label: "dog".into(),
            count: 1
        }]
    );
    assert!(shown.can_regenerate);
    let boxes = fx
        .album()
        .db()
        .read(|c| crate::regions::found(c, id, (tagger, &e.id)))
        .unwrap();
    assert_eq!(boxes.len(), 1);
    assert_eq!(boxes[0].score, Some(0.9));
    assert!(fx.row("cat.jpg", &e.id).is_none());
    assert!(!fx.status().started);

    let api = hf::tests::ApiFetch::detector();
    let (t, _tmp) = over_api(api);
    let preview = t
        .inspect_model(&format!(
            "{}/tree/{}",
            super::super::detect::REPO,
            super::super::detect::REVISION
        ))
        .unwrap();
    assert_eq!(preview.model.method, Method::Detect);
    assert_eq!(preview.model.words, None);
    assert!(!preview.model.makes_vectors);
    t.shutdown();
    drop(t);
}

#[test]
fn a_local_program_can_be_forced_without_starting_the_model_runtime() {
    let server = local::test_server::Server::start(local::test_server::ok(
        r#"{"text":"A new result.","labels":["fixture"]}"#,
    ));
    let mut fx = Fx::new(&["a.jpg", "b.jpg"]);
    let list = fx
        .tagging
        .add_tagger(&program_draft("Mine", &server.url))
        .unwrap();
    let tagger = &list.taggers[0].id;
    fx.open_idle();
    let reply = fx
        .tagging
        .rerun(fx.album(), fx.id("a.jpg"), tagger)
        .unwrap();
    assert_eq!(
        section(&reply, tagger).description.as_deref(),
        Some("A new result.")
    );
    assert_eq!(server.hits(), 1);
    assert_eq!(fx.factory_calls.load(Ordering::Relaxed), 0);
    assert!(!fx.status().started);
}

#[test]
fn a_forced_run_answers_when_loading_the_model_gets_stuck() {
    let mut fx = Fx::with_limits(
        &["lake.jpg"],
        Limits {
            load: Duration::from_millis(20),
            stuck: Duration::from_millis(20),
            ..Limits::default()
        },
    );
    fx.choose(None, Some(K));
    fx.control.hang_next_load(Duration::from_millis(400));
    fx.open_idle();
    let error = fx
        .tagging
        .rerun(fx.album(), fx.id("lake.jpg"), tagger::KEYWORDS_ID)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::TaggingTimeout);
    // Let the abandoned worker finish before its album's folder is removed.
    std::thread::sleep(Duration::from_millis(500));
    assert!(fx.row("lake.jpg", K).is_none());
}

#[test]
fn object_box_corrections_survive_retagging_and_undo_restores_the_model_box() {
    use crate::album::undo::{UndoOutcome, undo};
    use crate::regions::{
        self,
        corrections::{self, BoxChange},
    };

    let mut fx = Fx::new(&["lake.jpg"]);
    fx.choose(Some(D), None);
    fx.open_idle();
    let album = fx.album();
    let id = fx.id("lake.jpg");
    let rerun = || fx.tagging.rerun(album, id, tagger::DESCRIBE_ID).unwrap();
    let found = || {
        album
            .db()
            .read(|c| regions::found_with_ids(c, id, (tagger::DESCRIBE_ID, D)))
            .unwrap()
    };
    let manual = || album.db().read(|c| corrections::visible(c, id)).unwrap();

    rerun();
    let original = found();
    let (model_box, model) = &original[0];
    let expected = crate::tagging::tags::ObjectRegion {
        id: *model_box,
        label: model.label.clone(),
        score: model.score,
        x: model.at.x,
        y: model.at.y,
        w: model.at.w,
        h: model.at.h,
        part: false,
        checked: false,
        source: None,
    };
    let mut stale = expected.clone();
    stale.label.push_str(" old");
    assert!(corrections::change(album, id, Some(stale), BoxChange::Remove).is_err());
    corrections::change(
        album,
        id,
        Some(expected),
        BoxChange::Update {
            label: " Water bird ".into(),
            x: 0.12,
            y: 0.23,
            w: 0.34,
            h: 0.45,
        },
    )
    .unwrap();
    rerun();
    let remaining = found();
    assert_eq!(remaining.len(), 1);
    assert_ne!(remaining[0].1, *model);
    let corrected = &manual().unwrap()[0];
    assert_eq!(corrected.label, "water bird");
    assert_eq!(corrected.x, 0.12);

    corrections::change(album, id, Some(corrected.clone()), BoxChange::Remove).unwrap();
    assert!(manual().is_none());
    assert_eq!(undo(album).unwrap().outcome, UndoOutcome::Done);
    assert_eq!(manual().unwrap()[0].id, corrected.id);
    assert_eq!(undo(album).unwrap().outcome, UndoOutcome::Done);
    assert!(manual().is_none());
    assert!(found().contains(&original[0]));
    rerun();
    assert_eq!(found().len(), 2);

    corrections::change(
        album,
        id,
        None,
        BoxChange::Draw {
            label: "duck".into(),
            x: 0.2,
            y: 0.3,
            w: 0.1,
            h: 0.1,
        },
    )
    .unwrap();
    assert_eq!(manual().unwrap()[0].label, "duck");
    assert_eq!(undo(album).unwrap().outcome, UndoOutcome::Done);
    assert!(manual().is_none());
}

/// Issue 354: what a person says about a box is kept, and search and the
/// details follow it.
#[test]
fn a_box_said_to_be_right_is_kept_and_a_wrong_one_leaves_the_counts() {
    use crate::album::undo::undo;
    use crate::regions::corrections::{self, BoxChange};
    use crate::tagging::tags::ObjectRegion;

    let mut fx = Fx::new(&["lake.jpg"]);
    fx.choose(Some(D), None);
    fx.open_idle();
    let album = fx.album();
    let id = fx.id("lake.jpg");
    let rerun = || fx.tagging.rerun(album, id, tagger::DESCRIBE_ID).unwrap();
    let shown = || fx.tagging.photo_tags(album, id).unwrap();
    let boxes = || -> Vec<ObjectRegion> {
        section(&shown(), tagger::DESCRIBE_ID)
            .regions
            .clone()
            .unwrap_or_default()
    };
    let objects = || -> Vec<(String, u32)> {
        let mut all: Vec<_> = section(&shown(), tagger::DESCRIBE_ID)
            .objects
            .iter()
            .map(|o| (o.label.to_lowercase(), o.count))
            .collect();
        all.sort();
        all
    };
    let searched = || -> Vec<(String, u32)> {
        album
            .db()
            .read(move |c| {
                Ok(c.prepare(
                    "SELECT label, count FROM photo_labels
                      WHERE photo_id = ?1 AND kind = 'object' ORDER BY label, tagger",
                )
                .unwrap()
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect())
            })
            .unwrap()
    };
    let say = |b: &ObjectRegion, change| corrections::change(album, id, Some(b.clone()), change);

    rerun();
    let before = objects();
    assert_eq!(searched(), before);
    let found = boxes();
    assert_eq!(found.len(), 2);

    // Right: it leaves the model's list and stays counted once.
    say(&found[0], BoxChange::Confirm).unwrap();
    let kept = shown().manual_regions.unwrap();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].checked);
    assert_eq!(kept[0].source.as_deref(), Some(tagger::DESCRIBE_ID));
    assert_eq!(boxes().len(), 1);
    assert_eq!(objects(), before);
    rerun();
    assert_eq!(boxes().len(), 1, "the same find is not added again");
    assert_eq!(shown().manual_regions.unwrap().len(), 1);
    assert_eq!((objects(), searched()), (before.clone(), before.clone()));

    // And back, by the check box and by Undo.
    say(&kept[0], BoxChange::Unconfirm).unwrap();
    assert!(shown().manual_regions.is_none());
    assert_eq!(boxes().len(), 2);
    rerun();
    undo(album).unwrap();
    let back = shown().manual_regions.unwrap();
    assert_eq!((&back[0].label, back[0].x), (&kept[0].label, kept[0].x));
    assert_eq!(shown().manual_regions.unwrap().len(), 1);
    let kept = shown().manual_regions.unwrap();
    say(&kept[0], BoxChange::Unconfirm).unwrap();

    // Wrong: the label goes with its last box, also after another run.
    let wrong = boxes().remove(0);
    let left = boxes().iter().filter(|b| b.label == wrong.label).count() - 1;
    say(&wrong, BoxChange::Remove).unwrap();
    for _ in 0..2 {
        let now = objects();
        assert_eq!(
            now.iter()
                .find(|(l, _)| *l == wrong.label)
                .map_or(0, |(_, n)| *n as usize),
            left
        );
        assert_eq!(searched(), now);
        rerun();
    }
    undo(album).unwrap();
    assert_eq!((objects(), searched()), (before.clone(), before));

    // A box a person draws is found by its name.
    let draw = BoxChange::Draw {
        label: "Kayak".into(),
        x: 0.1,
        y: 0.1,
        w: 0.2,
        h: 0.2,
    };
    corrections::change(album, id, None, draw).unwrap();
    assert!(searched().contains(&("kayak".to_owned(), 1)));
    let drawn = shown().manual_regions.unwrap();
    assert_eq!((drawn[0].checked, &drawn[0].source), (true, &None));
    // There is no tagger for it to go back to.
    say(&drawn[0], BoxChange::Unconfirm).unwrap();
    assert!(searched().contains(&("kayak".to_owned(), 1)));
}

/// Issue 338: a face found, then named, renamed, unnamed and rejected.
#[test]
fn a_face_is_named_found_by_that_name_and_kept_when_tagged_again() {
    use crate::album::undo::undo;
    use crate::regions::naming::{self, FaceChange};
    use crate::tagging::tags::ObjectRegion;

    let mut fx = Fx::new(&["lake.jpg", "owl.jpg"]);
    let model = "fake-faces-detector";
    fx.install(model);
    fx.tagging
        .add_tagger(&draft("Faces", Method::FindFaces, model))
        .unwrap();
    fx.open_idle();
    let album = fx.album();
    let id = fx.id("lake.jpg");
    let faces = || -> Vec<ObjectRegion> {
        let tags = fx.tagging.photo_tags(album, id).unwrap();
        tags.faces.unwrap_or_default()
    };
    let names = || -> Vec<String> { faces().into_iter().map(|f| f.label).collect() };
    let people = |photo: i64| -> Vec<String> {
        album
            .db()
            .read(move |c| {
                Ok(c.prepare(
                    "SELECT p.name FROM photo_people pp JOIN people p ON p.id = pp.person_id
                      WHERE pp.photo_id = ?1 ORDER BY p.name",
                )
                .unwrap()
                .query_map([photo], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect())
            })
            .unwrap()
    };
    let count = || -> Option<u32> {
        let tags = fx.tagging.photo_tags(album, id).unwrap();
        let shown = tags.taggers.iter().find(|t| t.id == tagger::FACES_ID)?;
        assert!(shown.regions.as_ref().is_none_or(Vec::is_empty));
        shown.objects.first().map(|o| o.count)
    };
    let say = |f: &ObjectRegion, change| naming::change(album, id, f.clone(), change);
    let name = |n: &str| FaceChange::Name { name: n.to_owned() };
    let rerun = || fx.tagging.rerun(album, id, tagger::FACES_ID).unwrap();

    // Found, not named: nobody is in People yet.
    rerun();
    assert_eq!(names(), ["", ""]);
    assert_eq!(count(), Some(2));
    assert!(people(id).is_empty());
    assert!(faces()[0].source.as_deref() == Some(tagger::FACES_ID) && !faces()[0].checked);

    // A name takes the album's spelling and joins People.
    let other = fx.id("owl.jpg");
    let patch = serde_json::from_value(serde_json::json!({ "people": ["Ada Lovelace"] })).unwrap();
    crate::info::typed::set_info(album, vec![other], patch).unwrap();
    assert!(say(&faces()[0], name("  ")).is_err());
    say(&faces()[0], name(" ada  lovelace ")).unwrap();
    assert_eq!(names(), ["Ada Lovelace", ""]);
    assert_eq!(people(id), ["Ada Lovelace"]);
    assert!(faces()[0].checked);

    // Kept when the photo is looked at again, once, and still counted.
    rerun();
    assert_eq!(names(), ["Ada Lovelace", ""]);
    assert_eq!(count(), Some(2));

    // Another name takes the place of the first; Undo puts both back.
    say(&faces()[0], name("Bo")).unwrap();
    assert_eq!(
        (names(), people(id)),
        (vec!["Bo".into(), String::new()], vec!["Bo".into()])
    );
    undo(album).unwrap();
    assert_eq!(people(id), ["Ada Lovelace"]);
    assert_eq!(names(), ["Ada Lovelace", ""]);

    // Undo finds the face after another run replaced its row.
    say(&faces()[0], FaceChange::Unname).unwrap();
    let place = faces()[0].x;
    rerun();
    undo(album).unwrap();
    assert_eq!(names(), ["Ada Lovelace", ""]);
    assert_eq!(
        (people(id), faces()[0].x),
        (vec!["Ada Lovelace".into()], place)
    );

    // A name two faces have stays until both lost it.
    say(&faces()[1], name("Ada Lovelace")).unwrap();
    say(&faces()[0], FaceChange::Unname).unwrap();
    assert_eq!(people(id), ["Ada Lovelace"]);
    undo(album).unwrap();
    undo(album).unwrap();

    // Taking the name out of People leaves a face without one.
    let patch = serde_json::from_value(serde_json::json!({ "people": null })).unwrap();
    crate::info::typed::set_info(album, vec![id], patch).unwrap();
    assert_eq!(names(), ["", ""]);
    undo(album).unwrap();
    assert_eq!(names(), ["Ada Lovelace", ""]);

    // Not a face: gone, also after another run, and out of the count.
    say(&faces()[1], FaceChange::NotAFace).unwrap();
    rerun();
    assert_eq!((names(), count()), (vec!["Ada Lovelace".into()], Some(1)));
    say(&faces()[0], FaceChange::NotAFace).unwrap();
    assert_eq!((names().len(), count()), (0, None));
    assert!(people(id).is_empty());
    undo(album).unwrap();
    undo(album).unwrap();
    assert_eq!(names(), ["Ada Lovelace", ""]);
    assert_eq!(people(id), ["Ada Lovelace"]);
}

/// A face the file names and a face found at the same place are one.
#[test]
fn a_found_face_gives_way_to_the_one_the_file_names() {
    let mut fx = Fx::new(&["lake.jpg"]);
    let model = "fake-faces-detector";
    fx.install(model);
    fx.tagging
        .add_tagger(&draft("Faces", Method::FindFaces, model))
        .unwrap();
    fx.open_idle();
    let (album, id) = (fx.album(), fx.id("lake.jpg"));
    fx.tagging.rerun(album, id, tagger::FACES_ID).unwrap();
    album
        .db()
        .write(move |tx| {
            // More of the head than the model's box, around the same middle.
            tx.execute_batch(&format!(
                "INSERT INTO people (id, name) VALUES (9, 'Ada');
                 INSERT INTO photo_people VALUES ({id}, 9);
                 INSERT INTO regions (photo_id, kind, origin, label, x, y, w, h)
                 VALUES ({id}, 'face', 'file', 'Ada', 0.02, 0.05, 0.36, 0.6);"
            ))
            .unwrap();
            Ok(())
        })
        .unwrap();
    let faces = fx.tagging.photo_tags(album, id).unwrap().faces.unwrap();
    let shown: Vec<_> = faces
        .iter()
        .map(|f| (f.label.as_str(), f.source.is_some()))
        .collect();
    assert_eq!(shown, [("Ada", false), ("", true)]);
    let change = crate::regions::naming::FaceChange::NotAFace;
    assert!(
        crate::regions::naming::change(album, id, faces[0].clone(), change).is_err(),
        "the file's own face cannot be changed"
    );
}

/// Issue 356. The fake finds the same two people in every picture.
#[test]
fn a_named_face_is_recognised_in_the_other_photos_at_once() {
    use crate::album::undo::undo;
    use crate::regions::gallery::{self, AlbumFace, FaceGuess};
    use crate::regions::naming::{self, FaceChange, FaceIn};

    let mut fx = Fx::new(&["lake.jpg", "owl.jpg", "river.jpg"]);
    let model = "fake-faces-detector";
    fx.install(model);
    fx.tagging
        .add_tagger(&draft("Faces", Method::FindFaces, model))
        .unwrap();
    fx.open_idle();
    let album = fx.album();
    let ids = ["lake.jpg", "owl.jpg", "river.jpg"].map(|n| fx.id(n));
    for id in ids {
        fx.tagging.rerun(album, id, tagger::FACES_ID).unwrap();
    }
    let all = || gallery::album_faces(album, crate::regions::likeness::ALIKE).unwrap();
    // The face at the left or the right of a photo.
    let face = |id: i64, right: bool| -> AlbumFace {
        all()
            .faces
            .into_iter()
            .find(|f| f.photo == id && (f.region.x > 0.4) == right)
            .unwrap()
    };
    let sent = |f: &AlbumFace| FaceIn {
        photo: f.photo,
        region: f.region.clone(),
    };
    let name = |n: &str| FaceChange::Name { name: n.to_owned() };
    let ada = Some(FaceGuess {
        name: "Ada".into(),
        percent: 99,
    });

    // Nobody is known: the look-alikes are together.
    let before = all();
    assert_eq!((before.faces.len(), before.waiting), (6, 0));
    assert!(before.faces.iter().all(|f| f.guess.is_none()));
    assert_eq!(face(ids[0], false).group, face(ids[2], false).group);
    assert_ne!(face(ids[0], false).group, face(ids[0], true).group);

    // One name, and the others are recognised with no new run.
    naming::change_all(album, vec![sent(&face(ids[0], false))], name("Ada")).unwrap();
    assert_eq!(face(ids[1], false).guess, ada);
    assert_eq!(face(ids[1], true).guess, None);
    // The picker: the likeliest first.
    naming::change_all(album, vec![sent(&face(ids[0], true))], name("Bo")).unwrap();
    let picker = |f: &AlbumFace| -> Vec<(String, Option<u8>)> {
        gallery::people(album, f.photo, f.region.id)
            .unwrap()
            .into_iter()
            .map(|p| (p.name, p.percent))
            .collect()
    };
    let right = face(ids[1], true);
    assert_eq!(
        picker(&right),
        [("Bo".to_owned(), Some(99)), ("Ada".to_owned(), Some(1))]
    );
    // A face is not compared with itself.
    assert_eq!(picker(&face(ids[0], false))[1], ("Ada".to_owned(), None));

    // The other photos of somebody with a face: none, until a name is typed.
    assert!(all().faceless.is_empty());
    let patch = serde_json::from_value(serde_json::json!({ "people": ["ada"] })).unwrap();
    crate::info::typed::set_info(album, vec![ids[2]], patch).unwrap();
    let other: Vec<(String, i64)> = all()
        .faceless
        .into_iter()
        .map(|p| (p.name, p.photo))
        .collect();
    assert_eq!(other, [("Ada".to_owned(), ids[2])]);
    undo(album).unwrap();

    // "Not Ada" holds in a new run, until Undo.
    let no = FaceChange::NotPerson { name: "Ada".into() };
    naming::change_all(album, vec![sent(&face(ids[1], false))], no).unwrap();
    assert_eq!(face(ids[1], false).guess, None);
    fx.tagging.rerun(album, ids[1], tagger::FACES_ID).unwrap();
    let left = face(ids[1], false);
    assert_eq!(left.guess, None);
    assert_eq!(picker(&left)[1], ("Ada".to_owned(), None));
    undo(album).unwrap();
    assert_eq!(face(ids[1], false).guess, ada);

    // Two photos in one step, and one Undo for both.
    let two = vec![sent(&face(ids[1], false)), sent(&face(ids[2], false))];
    naming::change_all(album, two.clone(), name("Ada")).unwrap();
    assert_eq!(face(ids[2], false).region.label, "Ada");
    undo(album).unwrap();
    assert_eq!(face(ids[1], false).region.label, "");
    assert_eq!(face(ids[2], false).region.label, "");
    // All or none.
    let mut gone = two;
    gone[1].region.id = 9999;
    assert!(naming::change_all(album, gone, name("Ada")).is_err());
    assert_eq!(face(ids[1], false).region.label, "");

    // Everything about faces goes; People stay.
    gallery::delete(album).unwrap();
    assert!(all().faces.is_empty());
    let left: (i64, i64) = album
        .db()
        .read(|c| {
            Ok(c.query_row(
                "SELECT (SELECT count(*) FROM face_vectors) + (SELECT count(*) FROM tags),
                        (SELECT count(*) FROM photo_people)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap())
        })
        .unwrap();
    assert_eq!(left, (0, 2));
}

/// Issue 359: a person gets another name everywhere, and Undo takes it back.
#[test]
fn a_person_gets_another_name_on_every_photo_and_face() {
    use crate::album::undo::undo;
    use crate::info::rename::rename;
    use crate::regions::gallery;
    use crate::regions::naming::{self, FaceChange, FaceIn};

    let mut fx = Fx::new(&["lake.jpg", "owl.jpg", "river.jpg"]);
    let model = "fake-faces-detector";
    fx.install(model);
    fx.tagging
        .add_tagger(&draft("Faces", Method::FindFaces, model))
        .unwrap();
    fx.open_idle();
    let album = fx.album();
    let [lake, owl, river] = ["lake.jpg", "owl.jpg", "river.jpg"].map(|n| fx.id(n));
    for id in [lake, owl] {
        fx.tagging.rerun(album, id, tagger::FACES_ID).unwrap();
    }
    let set = |id: i64, people: &[&str]| {
        let patch = serde_json::from_value(serde_json::json!({ "people": people })).unwrap();
        crate::info::typed::set_info(album, vec![id], patch).unwrap();
    };
    // Every photo's People, the names of the faces that show, the faces
    // said not to be somebody, and the photos the search text finds.
    let state = |find: &str| {
        let find = find.to_owned();
        let rows = album
            .db()
            .read(move |c| {
                let list = |sql: &str| -> Vec<(i64, String)> {
                    c.prepare(sql)
                        .unwrap()
                        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                        .unwrap()
                        .map(Result::unwrap)
                        .collect()
                };
                let people = list(
                    "SELECT pp.photo_id, p.name FROM photo_people pp
                       JOIN people p ON p.id = pp.person_id ORDER BY pp.photo_id, p.name",
                );
                let refused = list("SELECT region_id, name FROM face_refusals ORDER BY 1, 2");
                let found: i64 = c
                    .query_row(
                        "SELECT count(*) FROM search WHERE search MATCH ?1",
                        [find],
                        |r| r.get(0),
                    )
                    .unwrap();
                Ok((people, refused, found))
            })
            .unwrap();
        let faces: Vec<_> = gallery::album_faces(album, crate::regions::likeness::ALIKE)
            .unwrap()
            .faces
            .into_iter()
            .filter(|f| !f.region.label.is_empty())
            .map(|f| (f.photo, f.region.label))
            .collect();
        (rows, faces)
    };
    let p = |id: i64, n: &str| (id, n.to_owned());
    let all = gallery::album_faces(album, crate::regions::likeness::ALIKE)
        .unwrap()
        .faces;
    let say = |photo: i64, right: bool, change| {
        let f = all
            .iter()
            .find(|f| f.photo == photo && (f.region.x > 0.4) == right)
            .unwrap();
        let face = FaceIn {
            photo,
            region: f.region.clone(),
        };
        naming::change_all(album, vec![face], change).unwrap();
    };
    say(
        lake,
        false,
        FaceChange::Name {
            name: "Ann Le".into(),
        },
    );
    say(lake, true, FaceChange::Name { name: "Bo".into() });
    say(
        owl,
        true,
        FaceChange::NotPerson {
            name: "Ann Le".into(),
        },
    );
    // No face of theirs in this one.
    set(river, &["Ann Le"]);
    let before = state("Le");
    assert_eq!(before.0.2, 2);

    // Everywhere, whatever the case it is asked for in.
    let done = rename(album, "ann le", "  Ann   Lee ").unwrap();
    assert_eq!((done.name.as_str(), done.photos), ("Ann Lee", 2));
    let after = state("Lee");
    assert_eq!(
        after.0.0,
        [p(lake, "Ann Lee"), p(lake, "Bo"), p(river, "Ann Lee")]
    );
    assert_eq!(after.0.1[0].1, "Ann Lee");
    assert_eq!(after.0.2, 2);
    assert_eq!(after.1.len(), 2);
    assert!(after.1.contains(&p(lake, "Ann Lee")));
    undo(album).unwrap();
    assert_eq!(state("Le"), before);

    // Another spelling of the same name.
    assert_eq!(rename(album, "Ann Le", "ANN LE").unwrap().name, "ANN LE");
    assert!(state("Le").1.contains(&p(lake, "ANN LE")));
    undo(album).unwrap();
    assert_eq!(state("Le"), before);

    // Somebody else's name: the two become one, as the album spells it.
    assert_eq!(rename(album, "Ann Le", "bo").unwrap().name, "Bo");
    assert_eq!(state("Le").0.0, [p(lake, "Bo"), p(river, "Bo")]);
    assert_eq!(state("Le").1, [p(lake, "Bo"), p(lake, "Bo")]);
    undo(album).unwrap();
    assert_eq!(state("Le"), before);

    // Nothing to do, and nobody to do it to.
    let steps = album.undo().len();
    rename(album, "Ann Le", "Ann Le").unwrap();
    assert!(rename(album, "Nobody", "Ann").is_err());
    assert!(rename(album, "Ann Le", "  ").is_err());
    assert_eq!((album.undo().len(), state("Le")), (steps, before));
}
