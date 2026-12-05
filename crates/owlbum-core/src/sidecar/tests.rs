use std::path::Path;
use std::time::Instant;

use owlbum_fixtures::encode::{self, Meta};
use serde_json::{Value, json};

use super::*;
use crate::album::OpenOptions;
use crate::events::Emitter;
use crate::info::typed::{InfoPatch, set_info};
use crate::scan::{Request, ScanEnv, Scanner};

struct Quiet;
impl Emitter for Quiet {
    fn emit_json(&self, _: &'static str, _: Value) {}
}

/// An album of real files with a scanner that writes sidecars at once.
pub(crate) struct Fx {
    pub scanner: Scanner,
    pub root: PathBuf,
    _tmp: tempfile::TempDir,
}

impl Fx {
    pub fn new(names: &[&str]) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("album");
        fs::create_dir_all(&root).unwrap();
        for (i, name) in names.iter().enumerate() {
            let img = owlbum_fixtures::picture::quadrants(40 + u32::try_from(i).unwrap(), 30);
            fs::write(root.join(name), encode::jpeg(&img, 90, &Meta::default())).unwrap();
        }
        let fx = Self::open(tmp, root);
        fx.scan();
        fx
    }

    fn open(tmp: tempfile::TempDir, root: PathBuf) -> Self {
        let root = crate::album::locate(&root).unwrap().root;
        let album = Arc::new(Album::open(&root, &OpenOptions::default()).unwrap());
        let mut env = ScanEnv::new(Arc::new(Quiet));
        env.sidecar_quiet = Duration::from_millis(10);
        Self {
            scanner: Scanner::new(album, env),
            root,
            _tmp: tmp,
        }
    }

    /// Closes the album and opens it again.
    pub fn reopen(self) -> Self {
        let Self {
            scanner,
            root,
            _tmp,
        } = self;
        drop(scanner);
        Self::open(_tmp, root)
    }

    pub fn album(&self) -> &Album {
        self.scanner.album()
    }

    pub fn scan(&self) -> crate::scan::ScanSummary {
        self.scanner.scan_and_wait(Request::default())
    }

    pub fn id(&self, name: &str) -> i64 {
        let name = name.to_owned();
        self.album()
            .db()
            .read(move |c| {
                Ok(
                    c.query_row("SELECT id FROM photos WHERE rel_path = ?1", [&name], |r| {
                        r.get(0)
                    })
                    .unwrap(),
                )
            })
            .unwrap()
    }

    pub fn set(&self, name: &str, patch: Value) {
        let patch: InfoPatch = serde_json::from_value(patch).unwrap();
        set_info(self.album(), vec![self.id(name)], patch).unwrap();
    }

    pub fn side(&self, name: &str) -> PathBuf {
        path_of(&self.root.join(name))
    }

    /// Waits until nothing is waiting to be written, and a little more for
    /// the write in hand.
    pub fn settle(&self) {
        let until = Instant::now() + Duration::from_secs(10);
        while self.album().sidecars().waiting() > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

fn title_of(path: &Path) -> Option<String> {
    xmp::read(&fs::read(path).ok()?)
        .text(Prop::Title)
        .map(str::to_owned)
}

#[test]
fn names() {
    assert!(is_sidecar("IMG_1.jpg.xmp") && is_sidecar("a.CR3.XMP"));
    assert!(!is_sidecar("IMG_1.xmp") && !is_sidecar("notes.txt.xmp") && !is_sidecar(".xmp"));
    assert_eq!(photo_of("trip/IMG_1.jpg.xmp"), Some("trip/IMG_1.jpg"));
    assert_eq!(path_of(Path::new("a/b.jpg")), Path::new("a/b.jpg.xmp"));
    assert_eq!(hash_of(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
}

#[test]
fn nothing_is_written_until_the_setting_is_on() {
    let fx = Fx::new(&["a.jpg"]);
    assert_eq!(
        status(fx.album()),
        SidecarStatus {
            enabled: false,
            waiting: 0
        }
    );
    fx.set("a.jpg", json!({ "title": "Owl" }));
    fx.settle();
    assert!(!fx.side("a.jpg").exists());
}

#[test]
fn turning_it_on_writes_every_photo_that_has_info_and_changes_follow() {
    let fx = Fx::new(&["a.jpg", "b.jpg"]);
    fx.set("a.jpg", json!({ "title": "Owl" }));
    assert!(set_enabled(fx.album(), true).unwrap().enabled);
    fx.settle();
    assert_eq!(title_of(&fx.side("a.jpg")).as_deref(), Some("Owl"));
    assert!(!fx.side("b.jpg").exists(), "no info, no file");

    fx.set(
        "b.jpg",
        json!({ "title": "Heron", "star": true, "people": ["Ada"] }),
    );
    fx.set("a.jpg", json!({ "title": "Barred owl" }));
    fx.settle();
    assert_eq!(title_of(&fx.side("a.jpg")).as_deref(), Some("Barred owl"));
    let b = xmp::read(&fs::read(fx.side("b.jpg")).unwrap());
    assert_eq!(b.text(Prop::Rating), Some("5"));
    assert_eq!(b.list(Prop::People), ["Ada"]);
    // Info emptied: the file Owlbum made goes.
    fx.set("a.jpg", json!({ "title": null }));
    fx.settle();
    assert!(!fx.side("a.jpg").exists());
    // The setting is the album's: it is still on after a reopen.
    let fx = fx.reopen();
    assert!(status(fx.album()).enabled);
    // Off: the files stay, and changes no longer reach them.
    set_enabled(fx.album(), false).unwrap();
    fx.set("b.jpg", json!({ "title": "Changed" }));
    fx.settle();
    assert_eq!(title_of(&fx.side("b.jpg")).as_deref(), Some("Heron"));
}

#[test]
fn another_programs_sidecar_is_merged_and_kept_when_owlbums_values_go() {
    let fx = Fx::new(&["a.jpg"]);
    let theirs = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:darktable="http://darktable.sf.net/" darktable:history_end="3"/></rdf:RDF></x:xmpmeta>"#;
    fs::write(fx.side("a.jpg"), theirs).unwrap();
    set_enabled(fx.album(), true).unwrap();
    fx.set("a.jpg", json!({ "title": "Owl" }));
    fx.settle();
    let text = fs::read_to_string(fx.side("a.jpg")).unwrap();
    assert!(text.contains("darktable:history_end=\"3\"") && text.contains("Owl"));
    fx.set("a.jpg", json!({ "title": null }));
    fx.settle();
    // Their file is whole again, but for a line end where Owlbum's values were.
    assert_eq!(
        fs::read_to_string(fx.side("a.jpg"))
            .unwrap()
            .replace('\n', ""),
        theirs
    );
}

#[test]
fn a_file_that_is_not_xmp_is_left_alone() {
    let fx = Fx::new(&["a.jpg"]);
    fs::write(fx.side("a.jpg"), b"not xml at all <").unwrap();
    set_enabled(fx.album(), true).unwrap();
    fx.set("a.jpg", json!({ "title": "Owl" }));
    fx.settle();
    assert_eq!(fs::read(fx.side("a.jpg")).unwrap(), b"not xml at all <");
}

#[test]
fn a_scan_does_not_read_owlbums_own_writes_back() {
    let fx = Fx::new(&["a.jpg"]);
    set_enabled(fx.album(), true).unwrap();
    fx.set("a.jpg", json!({ "title": "Owl" }));
    fx.settle();
    let before = fs::read(fx.side("a.jpg")).unwrap();
    assert_eq!(fx.scan().read_back, 0);
    fx.settle();
    assert_eq!(fs::read(fx.side("a.jpg")).unwrap(), before);
}

#[test]
fn what_another_program_wrote_and_the_album_does_not_hold_is_kept() {
    let fx = Fx::new(&["a.jpg"]);
    // Another program's file: a rating of 3, keywords and alternative text.
    let mut theirs = Info::default();
    theirs.add(Prop::Rating, "3");
    theirs.add(Prop::Subject, "holiday");
    theirs.add(Prop::AltText, "Two people on a beach.");
    let bytes = xmp::build(None, &Prop::ALL, &theirs, Wrapper::Sidecar)
        .unwrap()
        .unwrap();
    fs::write(fx.side("a.jpg"), bytes).unwrap();
    fx.scan();
    set_enabled(fx.album(), true).unwrap();
    fx.set("a.jpg", serde_json::json!({ "title": "Mine" }));
    fx.settle();
    let file = xmp::read(&fs::read(fx.side("a.jpg")).unwrap());
    assert_eq!(file.text(Prop::Title), Some("Mine"));
    assert_eq!(file.text(Prop::Rating), Some("3"));
    assert_eq!(file.list(Prop::Subject), ["holiday"]);
    assert_eq!(file.text(Prop::AltText), Some("Two people on a beach."));

    // The star is Owlbum's: it replaces a lower rating, and taking it
    // off takes its rating out.
    fx.set("a.jpg", serde_json::json!({ "star": true }));
    fx.settle();
    let file = xmp::read(&fs::read(fx.side("a.jpg")).unwrap());
    assert_eq!(file.text(Prop::Rating), Some("5"));
    fx.set("a.jpg", serde_json::json!({ "star": false }));
    fx.settle();
    let file = xmp::read(&fs::read(fx.side("a.jpg")).unwrap());
    assert_eq!(file.text(Prop::Rating), None);
    assert_eq!(file.list(Prop::Subject), ["holiday"]);
}
