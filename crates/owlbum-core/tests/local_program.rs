//! The Local program method's command form (docs/07-tagging.md, "Local
//! program") against a real program: `owlbum-program-fixture`, built from
//! `src/bin/owlbum-program-fixture.rs` for these tests.

use std::path::Path;
use std::time::{Duration, Instant};

use image::RgbImage;
use owlbum_core::tagging::backend::Deadline;
use owlbum_core::tagging::local::{self, Failure, Input, Program};
use owlbum_core::text::tagging as words;

const FIXTURE: &str = env!("CARGO_BIN_EXE_owlbum-program-fixture");

fn command(args: &[&str]) -> Program {
    Program::Command {
        program: FIXTURE.to_owned(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
    }
}

fn run_on(program: &Program, path: &Path, limit: Duration) -> Result<local::ProgramReply, Failure> {
    let rgb = RgbImage::new(8, 8);
    let input = Input {
        rgb: &rgb,
        path: Some(path),
        name: "a photo.jpg",
        title: "",
    };
    local::run(
        program,
        &input,
        &Deadline::after(limit),
        &local::scoring(None, None),
    )
}

/// A photo file in a folder of its own, with a name a shell would split.
fn photo() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("my photo; & \"quoted\".jpg");
    let path = if cfg!(windows) {
        // Windows file names cannot hold a double quote.
        dir.path().join("my photo; & it's.jpg")
    } else {
        path
    };
    std::fs::write(&path, b"not really a photo").unwrap();
    (dir, path)
}

const TEN: Duration = Duration::from_secs(10);

#[test]
fn the_program_gets_the_path_as_one_argument_and_its_reply_is_read() {
    let (_dir, path) = photo();
    let r = run_on(&command(&["reply", "{path}"]), &path, TEN).unwrap();
    let name = path.file_name().unwrap().to_string_lossy();
    assert_eq!(r.text, Some(format!("A photo called {name}.")));
    let labels: Vec<_> = r
        .labels
        .iter()
        .map(|l| (l.label.as_str(), l.score))
        .collect();
    assert_eq!(labels, [("fixture", 1.0), ("second label", 0.75)]);
}

#[test]
fn arguments_are_passed_as_given_with_no_shell() {
    let (_dir, path) = photo();
    let r = run_on(
        &command(&["args", "--file={path}", "two words", "$HOME %PATH% `x`"]),
        &path,
        TEN,
    )
    .unwrap();
    assert_eq!(
        r.text,
        Some(format!(
            "--file={}|two words|$HOME %PATH% `x`",
            path.display()
        ))
    );
}

#[test]
fn image_is_a_jpeg_of_the_thumbnail_and_is_deleted_after() {
    let (_dir, path) = photo();
    let r = run_on(&command(&["image", "{image}"]), &path, TEN).unwrap();
    assert_eq!(r.labels[0].label, "picture");
    let given = std::path::PathBuf::from(r.text.unwrap());
    assert!(
        given
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("owlbum-photo-")
    );
    assert!(!given.exists(), "the picture was left behind: {given:?}");
}

#[test]
fn failures_are_worded() {
    let (_dir, path) = photo();
    assert_eq!(
        run_on(&command(&["fail"]), &path, TEN),
        Err(Failure::Failed(words::program_failed(
            Some(3),
            "the model file is missing"
        )))
    );
    assert_eq!(
        run_on(&command(&["garbage"]), &path, TEN),
        Err(Failure::Failed(words::REPLY_NOT_JSON.to_owned()))
    );
    assert_eq!(
        run_on(&command(&["big"]), &path, TEN),
        Err(Failure::Failed(words::PROGRAM_TOO_MUCH.to_owned()))
    );
    let missing = Program::Command {
        program: format!("{FIXTURE}-not-there"),
        args: Vec::new(),
    };
    let Err(Failure::Failed(m)) = run_on(&missing, &path, TEN) else {
        panic!("a missing program is a failure");
    };
    assert!(m.starts_with("Couldn't start"), "{m}");
}

#[test]
fn a_program_past_its_time_limit_is_killed() {
    let (_dir, path) = photo();
    let start = Instant::now();
    assert_eq!(
        run_on(&command(&["sleep"]), &path, Duration::from_millis(500)),
        Err(Failure::Timeout)
    );
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "returned after {:?}",
        start.elapsed()
    );
}

#[test]
fn a_child_the_program_started_is_stopped_with_it() {
    let (_dir, path) = photo();
    let folder = tempfile::tempdir().unwrap();
    let start = Instant::now();
    assert_eq!(
        run_on(
            &command(&["spawn", &folder.path().to_string_lossy()]),
            &path,
            Duration::from_millis(1500),
        ),
        Err(Failure::Timeout)
    );
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "returned after {:?}",
        start.elapsed()
    );
    assert!(
        folder.path().join("started").exists(),
        "the child never started"
    );
    // The child writes `survived` two seconds after it starts.
    std::thread::sleep(Duration::from_secs(3));
    assert!(
        !folder.path().join("survived").exists(),
        "the child outlived the time limit"
    );
}
