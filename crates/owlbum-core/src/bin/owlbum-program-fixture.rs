//! A stand-in for a user's tagging program, for the Local program tests
//! (`tests/local_program.rs`; docs/07-tagging.md, "Local program"). Not
//! shipped. The first argument says what to do:
//!
//! - `reply <file>`: answers text naming the file and two labels, after
//!   checking the file is there;
//! - `args <a> <b> …`: answers the arguments it got, joined by `|`;
//! - `image <file>`: checks the file is a JPEG and answers its path and
//!   a label;
//! - `fail`: writes to stderr and ends with code 3;
//! - `sleep`: waits 30 seconds;
//! - `garbage`: answers text that is not JSON;
//! - `big`: answers 2 MB.
//! - `spawn <folder>`: starts a copy of itself as `child <folder>`, which
//!   would outlive it, then waits 30 seconds;
//! - `child <folder>`: writes `started` in the folder at once and
//!   `survived` two seconds later (a test sees whether it was stopped).

use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map_or("", String::as_str);
    let rest = &args[args.len().min(1)..];
    let mut out = std::io::stdout();
    match mode {
        "reply" => {
            let file = rest.first().cloned().unwrap_or_default();
            if !std::path::Path::new(&file).is_file() {
                eprintln!("no such file: {file}");
                std::process::exit(2);
            }
            let name = std::path::Path::new(&file)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let reply = serde_json::json!({
                "text": format!("A photo called {name}."),
                "labels": ["fixture", { "label": "Second Label", "score": 0.75 }],
            });
            let _ = writeln!(out, "{reply}");
        }
        "args" => {
            let reply = serde_json::json!({ "text": rest.join("|") });
            let _ = writeln!(out, "{reply}");
        }
        "image" => {
            let file = rest.first().cloned().unwrap_or_default();
            let bytes = std::fs::read(&file).unwrap_or_default();
            if !bytes.starts_with(&[0xFF, 0xD8]) {
                eprintln!("not a JPEG: {file}");
                std::process::exit(2);
            }
            let reply = serde_json::json!({ "text": file, "labels": ["picture"] });
            let _ = writeln!(out, "{reply}");
        }
        "fail" => {
            eprintln!("the model file is missing");
            std::process::exit(3);
        }
        "sleep" => std::thread::sleep(std::time::Duration::from_secs(30)),
        "garbage" => {
            let _ = writeln!(out, "this is not JSON");
        }
        "spawn" => {
            let folder = rest.first().cloned().unwrap_or_default();
            let me = std::env::current_exe().expect("the fixture's own path");
            // Not waited for: it is meant to be left behind.
            #[allow(clippy::zombie_processes)]
            let _child = std::process::Command::new(me)
                .args(["child", &folder])
                .spawn()
                .expect("the child starts");
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
        "child" => {
            let folder = std::path::PathBuf::from(rest.first().cloned().unwrap_or_default());
            let _ = std::fs::write(folder.join("started"), b"");
            std::thread::sleep(std::time::Duration::from_secs(2));
            let _ = std::fs::write(folder.join("survived"), b"");
        }
        "big" => {
            let _ = write!(out, r#"{{"text": "{}"}}"#, "x".repeat(2 * 1024 * 1024));
        }
        _ => {
            eprintln!("unknown mode {mode}");
            std::process::exit(64);
        }
    }
}
