//! The Local program method (docs/07-tagging.md, "Local program"): a tagger
//! that hands each photo to a program on this computer and reads back a
//! small JSON reply, `{ "text": "…", "labels": ["…" or {"label", "score"}] }`.
//!
//! Two forms:
//!
//! - **Command**: an executable and its arguments, run once per photo. The
//!   placeholders `{path}` (the photo's file), `{image}` (a JPEG of its
//!   medium thumbnail, written to a temporary file for the run) and
//!   `{title}` (its typed title) are filled in inside each argument, and each argument stays one argument: nothing
//!   goes through a shell. The reply is read from stdout; stderr is kept for
//!   the error. The program, and everything it started, is killed when it
//!   passes its time limit; what it leaves running is stopped when the run
//!   ends ([`tree`]).
//! - **Endpoint**: an `http://` address on this computer (`localhost`,
//!   `127.0.0.1` or `[::1]` only). The photo is POSTed as JSON with the
//!   medium thumbnail as base64 JPEG; a body template makes the request fit
//!   a server such as Ollama. No redirect is followed and no proxy is used,
//!   so the photo never leaves the computer.
//!
//! Every run goes through [`run`], for the queue and for "Test on this
//! photo" alike.

use std::ffi::OsString;
use std::io::Read;
use std::net::ToSocketAddrs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use image::RgbImage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use self::tree::Tree;
use super::backend::Deadline;
use super::catalogue::{Family, Licence, Method, ModelChoice, Size};
use super::results::Scoring;
use super::tagger::clean_word;
use crate::regions::Rect;
use crate::text::tagging as words;

mod tree;

/// The time limit when the tagger gives none, in seconds.
pub const DEFAULT_TIME_LIMIT: u32 = 60;
/// The longest time limit, in seconds.
pub const MAX_TIME_LIMIT: u32 = 600;
/// The largest reply read, in bytes.
pub const MAX_REPLY: usize = 1024 * 1024;
/// The most of stderr kept, in bytes.
const MAX_STDERR: usize = 64 * 1024;
/// The longest text kept, in characters.
pub const MAX_TEXT: usize = 2000;
/// The longest label kept, in characters.
const MAX_LABEL: usize = 100;
/// The most labels a reply may hold.
const MAX_REPLY_LABELS: usize = 1000;
/// The most arguments of a command.
pub const MAX_ARGS: usize = 50;
/// The longest argument, in characters.
pub const MAX_ARG: usize = 4096;
/// The largest body template, in bytes.
pub const MAX_BODY: usize = 64 * 1024;
/// The most labels kept when the tagger gives no number.
pub const DEFAULT_MAX_LABELS: usize = 20;
/// The JPEG quality of the picture sent.
const JPEG_QUALITY: u8 = 85;

/// The key every Local program tagger's rows have for a model: there is
/// no model to download, check or load. Not in the catalogue.
pub static MODEL: ModelChoice = ModelChoice {
    id: "local-program",
    method: Method::LocalProgram,
    family: Family::Program,
    size: Size::Smaller,
    label: "Local program",
    repo: "",
    revision: "",
    files: &[],
    licence: Licence::Other("none"),
    seconds_per_photo: 0.0,
    dim: None,
    keyword_threshold: None,
    meaning_threshold: None,
};

/// What a Local program tagger runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "form", rename_all = "snake_case")]
pub enum Program {
    /// An executable on this computer and its arguments, one argument per
    /// entry; `{path}`, `{image}` and `{title}` are filled in inside each.
    Command {
        program: String,
        #[serde(default)]
        args: Vec<String>,
    },
    /// An `http://` address on this computer. `body` is a JSON template
    /// whose strings may hold `{image}`, `{path}`, `{name}` and `{title}`;
    /// null sends `{"image": …, "name": …, "path": …, "title": …}`.
    Endpoint {
        url: String,
        #[serde(default)]
        body: Option<String>,
    },
}

/// One label of a reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ProgramLabel {
    pub label: String,
    /// From 0 to 1; 1 when the program gave none.
    pub score: f32,
}

/// A located label on the upright picture the program received.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ProgramRegion {
    pub label: String,
    pub score: Option<f32>,
    pub rect: Rect,
}

/// A reply, checked and cleaned: what is stored, and what "Test on this
/// photo" shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct ProgramReply {
    pub text: Option<String>,
    /// Best first, lower case, those under the threshold left out.
    pub labels: Vec<ProgramLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub regions: Option<Vec<ProgramRegion>>,
}

/// Why a run gave no reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The sentence to store and show.
    Failed(String),
    /// The run passed its time limit and was ended.
    Timeout,
    /// The run was told to stop (the album closed).
    Stopped,
}

/// The photo given to a program.
pub struct Input<'a> {
    /// The medium thumbnail.
    pub rgb: &'a RgbImage,
    /// The photo's file, when it is known.
    pub path: Option<&'a Path>,
    /// The file name.
    pub name: &'a str,
    /// The photo's typed title (issue 316), empty when it has none.
    pub title: &'a str,
}

/// Checks a program as the user gave it and answers it tidied: the
/// executable trimmed (and unquoted), the address made whole, an empty body
/// template made null. `Err` is the sentence to show.
pub fn check(program: &Program) -> Result<Program, String> {
    match program {
        Program::Command { program, args } => {
            let exe = program.trim();
            let exe = exe
                .strip_prefix('"')
                .and_then(|e| e.strip_suffix('"'))
                .unwrap_or(exe)
                .trim();
            if exe.is_empty() || exe.contains('\0') {
                return Err(words::PROGRAM_EMPTY.to_owned());
            }
            if args.len() > MAX_ARGS
                || args
                    .iter()
                    .any(|a| a.chars().count() > MAX_ARG || a.contains('\0'))
            {
                return Err(words::PROGRAM_ARGS.to_owned());
            }
            Ok(Program::Command {
                program: exe.to_owned(),
                args: args.clone(),
            })
        }
        Program::Endpoint { url, body } => {
            let url = check_url(url)?;
            let body = body.as_deref().map(str::trim).filter(|b| !b.is_empty());
            if let Some(b) = body
                && (b.len() > MAX_BODY || serde_json::from_str::<Value>(b).is_err())
            {
                return Err(words::PROGRAM_BODY.to_owned());
            }
            Ok(Program::Endpoint {
                url,
                body: body.map(str::to_owned),
            })
        }
    }
}

/// The hosts an endpoint may have: this computer only.
const LOOPBACK: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// An endpoint address made whole (`localhost:11434/x` becomes
/// `http://localhost:11434/x`), when it is `http://` to a loopback host
/// with no user name, an optional port and any path. `Err` is the sentence
/// to show.
pub fn check_url(text: &str) -> Result<String, String> {
    let t = text.trim();
    if t.is_empty()
        || t.chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(words::LOCAL_URL_BAD.to_owned());
    }
    let whole = if t.contains("://") {
        t.to_owned()
    } else {
        format!("http://{t}")
    };
    let Some((scheme, rest)) = whole.split_once("://") else {
        return Err(words::LOCAL_URL_BAD.to_owned());
    };
    if !scheme.eq_ignore_ascii_case("http") {
        return Err(words::LOCAL_URL_SCHEME.to_owned());
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    if authority.contains('@') {
        return Err(words::local_url_not_loopback(authority));
    }
    let (host, port) = if authority.starts_with('[') {
        let close = authority
            .find(']')
            .ok_or_else(|| words::LOCAL_URL_BAD.to_owned())?;
        let (h, after) = authority.split_at(close + 1);
        match after {
            "" => (h, None),
            _ => match after.strip_prefix(':') {
                Some(p) => (h, Some(p)),
                None => return Err(words::LOCAL_URL_BAD.to_owned()),
            },
        }
    } else {
        match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        }
    };
    let host = host.to_ascii_lowercase();
    if !LOOPBACK.contains(&host.as_str()) {
        return Err(words::local_url_not_loopback(if host.is_empty() {
            authority
        } else {
            &host
        }));
    }
    let port = match port {
        None => String::new(),
        Some(p) => match p.parse::<u16>() {
            Ok(n) if n > 0 && p.bytes().all(|b| b.is_ascii_digit()) => format!(":{n}"),
            _ => return Err(words::LOCAL_URL_BAD.to_owned()),
        },
    };
    let path = if path.is_empty() { "/" } else { path };
    Ok(format!("http://{host}{port}{path}"))
}

/// Runs `program` on one photo and answers its reply, checked and kept
/// by `scoring`. Returns by the deadline: a command still running then is
/// killed, an address still answering is left to its own time limit.
pub fn run(
    program: &Program,
    input: &Input<'_>,
    deadline: &Deadline,
    scoring: &Scoring,
) -> Result<ProgramReply, Failure> {
    let program = check(program).map_err(Failure::Failed)?;
    let raw = match &program {
        Program::Command { program, args } => run_command(program, args, input, deadline)?,
        Program::Endpoint { url, body } => run_endpoint(url, body.as_deref(), input, deadline)?,
    };
    parse_reply(&raw, scoring).map_err(Failure::Failed)
}

/// A temporary JPEG of the thumbnail, deleted when dropped.
struct TempImage(PathBuf);

impl Drop for TempImage {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn jpeg(rgb: &RgbImage) -> Result<Vec<u8>, Failure> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(rgb)
        .map_err(|e| Failure::Failed(e.to_string()))?;
    Ok(out)
}

/// One argument with its placeholders filled in.
fn fill_arg(
    arg: &str,
    input: &Input<'_>,
    temp: &mut Option<TempImage>,
) -> Result<OsString, Failure> {
    let mut out = OsString::new();
    let mut rest = arg;
    loop {
        let next = ["{path}", "{image}", "{title}"]
            .iter()
            .filter_map(|p| rest.find(p).map(|i| (i, *p)))
            .min_by_key(|(i, _)| *i);
        let Some((i, what)) = next else {
            out.push(rest);
            return Ok(out);
        };
        out.push(&rest[..i]);
        if what == "{title}" {
            out.push(input.title);
        } else if what == "{path}" {
            let path = input
                .path
                .ok_or_else(|| Failure::Failed(words::PROGRAM_NEEDS_PATH.to_owned()))?;
            out.push(path.as_os_str());
        } else {
            if temp.is_none() {
                let file = std::env::temp_dir().join(format!(
                    "owlbum-photo-{}.jpg",
                    uuid::Uuid::new_v4().simple()
                ));
                let bytes = jpeg(input.rgb)?;
                std::fs::write(&file, bytes).map_err(|e| Failure::Failed(e.to_string()))?;
                *temp = Some(TempImage(file));
            }
            if let Some(t) = temp.as_ref() {
                out.push(t.0.as_os_str());
            }
        }
        rest = &rest[i + what.len()..];
    }
}

/// What a pipe gave: at most its cap, and whether there was more.
#[derive(Default)]
struct Captured {
    bytes: Vec<u8>,
    over: bool,
}

/// Reads a pipe to its end on its own thread, keeping at most `cap` bytes
/// (the rest is read and dropped, so the program never blocks on a full
/// pipe).
fn drain(pipe: Option<impl Read + Send + 'static>, cap: usize) -> mpsc::Receiver<Captured> {
    let (tx, rx) = mpsc::channel();
    let Some(mut pipe) = pipe else {
        let _ = tx.send(Captured::default());
        return rx;
    };
    // When the thread cannot start, the sender goes with the closure and
    // the receiver sees the pipe as never ending.
    let _ = std::thread::Builder::new()
        .name("owlbum-local-pipe".into())
        .spawn(move || {
            let mut got = Captured::default();
            let mut buf = [0u8; 8192];
            loop {
                match pipe.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let room = cap.saturating_sub(got.bytes.len());
                        got.bytes.extend_from_slice(&buf[..n.min(room)]);
                        got.over |= n > room;
                    }
                }
            }
            let _ = tx.send(got);
        });
    rx
}

/// The end of what the program wrote to stderr: its last lines, at most
/// 300 characters.
fn tail(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim();
    let n = text.chars().count();
    if n <= 300 {
        return text.to_owned();
    }
    let cut: String = text.chars().skip(n - 300).collect();
    format!("…{cut}")
}

fn run_command(
    program: &str,
    args: &[String],
    input: &Input<'_>,
    deadline: &Deadline,
) -> Result<String, Failure> {
    let mut temp = None;
    let mut argv = Vec::with_capacity(args.len());
    for a in args {
        argv.push(fill_arg(a, input, &mut temp)?);
    }
    let mut cmd = Command::new(program);
    cmd.args(&argv)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console window flashes up for each photo.
        cmd.creation_flags(0x0800_0000);
    }
    Tree::prepare(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| Failure::Failed(words::program_not_started(program, &e.to_string())))?;
    // Dropped at the end of the run, which stops whatever the program left
    // running.
    let mut tree = Tree::of(&child);
    let out = drain(child.stdout.take(), MAX_REPLY);
    let err = drain(child.stderr.take(), MAX_STDERR);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(e) => {
                tree.kill(&mut child);
                return Err(Failure::Failed(words::program_not_started(
                    program,
                    &e.to_string(),
                )));
            }
        }
        if deadline.expired() {
            tree.kill(&mut child);
            return Err(if deadline.stopped() {
                Failure::Stopped
            } else {
                Failure::Timeout
            });
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // A program that left a child behind holding the pipes: its output
    // never ends. The reader threads are left to finish on their own.
    let wait = deadline
        .remaining()
        .clamp(Duration::from_millis(200), Duration::from_secs(2));
    let stdout = out
        .recv_timeout(wait)
        .map_err(|_| Failure::Failed(words::PROGRAM_OUTPUT_OPEN.to_owned()))?;
    let stderr = err
        .recv_timeout(Duration::from_millis(200))
        .unwrap_or_default();
    drop(temp);
    if !status.success() {
        return Err(Failure::Failed(words::program_failed(
            status.code(),
            &tail(&stderr.bytes),
        )));
    }
    if stdout.over {
        return Err(Failure::Failed(words::PROGRAM_TOO_MUCH.to_owned()));
    }
    Ok(String::from_utf8_lossy(&stdout.bytes).into_owned())
}

/// Standard base64 with padding.
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ABC[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Fills the placeholders inside every string of a template.
fn fill_json(v: &mut Value, image: &str, path: &str, input: &Input<'_>) {
    match v {
        Value::String(s) => {
            if s.contains('{') {
                *s = fill_text(
                    s,
                    &[
                        ("{image}", image),
                        ("{path}", path),
                        ("{name}", input.name),
                        ("{title}", input.title),
                    ],
                );
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| fill_json(x, image, path, input)),
        Value::Object(o) => o
            .values_mut()
            .for_each(|x| fill_json(x, image, path, input)),
        _ => {}
    }
}

/// `s` with each placeholder replaced in one pass, so a value that holds
/// another placeholder's text (a title typed as "{image}") stays as typed.
fn fill_text(s: &str, with: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let next = with
            .iter()
            .filter_map(|(p, v)| rest.find(p).map(|i| (i, *p, *v)))
            .min_by_key(|(i, _, _)| *i);
        let Some((i, p, v)) = next else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..i]);
        out.push_str(v);
        rest = &rest[i + p.len()..];
    }
}

/// The JSON POSTed to an endpoint.
fn request_body(template: Option<&str>, input: &Input<'_>) -> Result<String, Failure> {
    let image = base64(&jpeg(input.rgb)?);
    let path = input
        .path
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let body = match template {
        None => serde_json::json!({
            "image": image, "name": input.name, "path": path, "title": input.title,
        }),
        Some(t) => {
            let mut v: Value = serde_json::from_str(t)
                .map_err(|_| Failure::Failed(words::PROGRAM_BODY.to_owned()))?;
            fill_json(&mut v, &image, &path, input);
            v
        }
    };
    Ok(body.to_string())
}

/// True when every address `url`'s host names is this computer (a hosts
/// file could point `localhost` elsewhere).
fn resolves_to_loopback(url: &str) -> bool {
    let rest = url.strip_prefix("http://").unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let with_port = if authority.ends_with(']') || !authority.contains(':') {
        format!("{authority}:80")
    } else {
        authority.to_owned()
    };
    match with_port.to_socket_addrs() {
        Ok(addrs) => {
            let addrs: Vec<_> = addrs.collect();
            !addrs.is_empty() && addrs.iter().all(|a| a.ip().is_loopback())
        }
        Err(_) => false,
    }
}

fn run_endpoint(
    url: &str,
    template: Option<&str>,
    input: &Input<'_>,
    deadline: &Deadline,
) -> Result<String, Failure> {
    if !resolves_to_loopback(url) {
        return Err(Failure::Failed(words::local_url_not_loopback(url)));
    }
    let body = request_body(template, input)?;
    let url = url.to_owned();
    let limit = deadline.remaining().max(Duration::from_millis(1));
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("owlbum-local-endpoint".into())
        .spawn(move || {
            let _ = tx.send(post(&url, body, limit));
        })
        .map_err(|e| Failure::Failed(e.to_string()))?;
    // The call runs on its own thread so that closing the album ends the
    // wait at once; the call itself ends by its own time limit.
    loop {
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(r) => return r,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if deadline.expired() {
                    return Err(if deadline.stopped() {
                        Failure::Stopped
                    } else {
                        Failure::Timeout
                    });
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(Failure::Failed(words::endpoint_unreachable("no answer")));
            }
        }
    }
}

/// One POST, following no redirect and using no proxy.
fn post(url: &str, body: String, limit: Duration) -> Result<String, Failure> {
    let config = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        // A proxy from the environment would carry the photo off the
        // computer.
        .proxy(None)
        .timeout_global(Some(limit))
        .user_agent(format!("Owlbum/{}", env!("CARGO_PKG_VERSION")))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let res = agent
        .post(url)
        .header("Content-Type", "application/json")
        .send(body)
        .map_err(|e| match e {
            ureq::Error::Timeout(_) => Failure::Timeout,
            e => Failure::Failed(words::endpoint_unreachable(&e.to_string())),
        })?;
    let status = res.status().as_u16();
    if (300..400).contains(&status) {
        return Err(Failure::Failed(words::ENDPOINT_REDIRECT.to_owned()));
    }
    let mut bytes = Vec::new();
    res.into_body()
        .into_reader()
        .take(MAX_REPLY as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Failure::Failed(words::endpoint_unreachable(&e.to_string())))?;
    if !(200..300).contains(&status) {
        return Err(Failure::Failed(words::endpoint_status(
            status,
            &tail(&bytes),
        )));
    }
    if bytes.len() > MAX_REPLY {
        return Err(Failure::Failed(words::PROGRAM_TOO_MUCH.to_owned()));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// A server's own wrapping taken off: Ollama's `/api/generate` puts the
/// model's answer in `response`, `/api/chat` in `message.content`. An
/// answer that is JSON is read as the reply; any other answer is its text.
fn unwrap_server(v: Value) -> Value {
    let Some(o) = v.as_object() else { return v };
    if o.contains_key("text") || o.contains_key("labels") {
        return v;
    }
    let inner = o
        .get("response")
        .and_then(Value::as_str)
        .or_else(|| o.get("message")?.get("content")?.as_str());
    match inner {
        Some(s) => match serde_json::from_str::<Value>(s.trim()) {
            Ok(j) if j.is_object() => j,
            _ => serde_json::json!({ "text": s }),
        },
        None => v,
    }
}

/// Checks a reply and keeps its labels by `scoring`. `Err` is the sentence
/// to show.
pub fn parse_reply(raw: &str, scoring: &Scoring) -> Result<ProgramReply, String> {
    if raw.len() > MAX_REPLY {
        return Err(words::PROGRAM_TOO_MUCH.to_owned());
    }
    let v: Value =
        serde_json::from_str(raw.trim()).map_err(|_| words::REPLY_NOT_JSON.to_owned())?;
    let v = unwrap_server(v);
    let o = v
        .as_object()
        .ok_or_else(|| words::REPLY_NOT_OBJECT.to_owned())?;
    let text = match o.get("text") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let s = s.trim();
            (!s.is_empty()).then(|| s.chars().take(MAX_TEXT).collect::<String>())
        }
        Some(_) => return Err(words::REPLY_TEXT.to_owned()),
    };
    let list = match o.get("labels") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) => a.clone(),
        Some(_) => return Err(words::REPLY_LABELS.to_owned()),
    };
    if list.len() > MAX_REPLY_LABELS {
        return Err(words::REPLY_TOO_MANY.to_owned());
    }
    let mut labels: Vec<ProgramLabel> = Vec::new();
    let mut regions = Vec::new();
    for (i, item) in list.iter().enumerate() {
        let (label, score) = match item {
            Value::String(s) => (s.as_str(), 1.0),
            Value::Object(l) => {
                let label = l.get("label").and_then(Value::as_str);
                let score = match l.get("score") {
                    None | Some(Value::Null) => Some(1.0),
                    Some(s) => s.as_f64().filter(|s| (0.0..=1.0).contains(s)),
                };
                match (label, score) {
                    (Some(l), Some(s)) => (l, s as f32),
                    _ => return Err(words::reply_label(i + 1)),
                }
            }
            _ => return Err(words::reply_label(i + 1)),
        };
        let label: String = clean_word(label).chars().take(MAX_LABEL).collect();
        if label.is_empty() {
            continue;
        }
        if score >= scoring.threshold
            && let Some(rect) = reply_box(item)
        {
            regions.push(ProgramRegion {
                label: label.clone(),
                score: item.get("score").and_then(Value::as_f64).map(|_| score),
                rect,
            });
        }
        match labels.iter_mut().find(|l| l.label == label) {
            Some(l) => l.score = l.score.max(score),
            None => labels.push(ProgramLabel { label, score }),
        }
    }
    if text.is_none() && labels.is_empty() {
        return Err(words::REPLY_EMPTY.to_owned());
    }
    labels.retain(|l| l.score >= scoring.threshold);
    labels.sort_by(|a, b| b.score.total_cmp(&a.score));
    labels.truncate(scoring.max);
    regions.retain(|r| labels.iter().any(|label| label.label == r.label));
    Ok(ProgramReply {
        text,
        labels,
        regions: (!regions.is_empty()).then_some(regions),
    })
}

fn reply_box(item: &Value) -> Option<Rect> {
    let at = item.get("box")?;
    let x = at.get("x")?.as_f64()?;
    let y = at.get("y")?.as_f64()?;
    let w = at.get("w")?.as_f64()?;
    let h = at.get("h")?.as_f64()?;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    Rect::between((x, y), (x + w, y + h))
}

/// How a Local program tagger keeps labels: its own threshold (none by
/// default) and most labels (20 by default).
pub fn scoring(threshold: Option<f32>, max_labels: Option<u32>) -> Scoring {
    Scoring {
        threshold: threshold.unwrap_or(0.0),
        floor: None,
        max: max_labels.map_or(DEFAULT_MAX_LABELS, |n| n as usize),
        closer: false,
    }
}

/// A tagger's time limit.
pub fn time_limit(seconds: Option<u32>) -> Duration {
    Duration::from_secs(u64::from(
        seconds
            .unwrap_or(DEFAULT_TIME_LIMIT)
            .clamp(1, MAX_TIME_LIMIT),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keep_all() -> Scoring {
        scoring(None, None)
    }

    #[test]
    fn only_loopback_addresses_are_allowed() {
        for (given, want) in [
            (
                "http://localhost:11434/api/generate",
                "http://localhost:11434/api/generate",
            ),
            (
                "localhost:11434/api/generate",
                "http://localhost:11434/api/generate",
            ),
            ("HTTP://LocalHost", "http://localhost/"),
            ("http://127.0.0.1:8080?x=1", "http://127.0.0.1:8080?x=1"),
            ("http://[::1]:9000/tag", "http://[::1]:9000/tag"),
            ("[::1]", "http://[::1]/"),
        ] {
            assert_eq!(check_url(given).as_deref(), Ok(want), "{given}");
        }
        for bad in [
            "http://example.com/",
            "http://localhost.evil.com/",
            "http://127.0.0.1.evil.com/",
            "http://evil.com/localhost",
            "http://user@localhost/",
            "http://localhost@evil.com/",
            "http://127.0.0.2/",
            "http://0.0.0.0:80/",
            "http://192.168.1.10/",
            "http://[::2]/",
            "https://localhost/",
            "ftp://localhost/",
            "http://localhost:99999/",
            "http://localhost:/x",
            "http://localhost:80x/",
            "http://localhost\\@evil.com/",
            "http://local host/",
            "",
        ] {
            assert!(check_url(bad).is_err(), "{bad} was allowed");
        }
    }

    #[test]
    fn a_program_is_checked_and_tidied() {
        let c = check(&Program::Command {
            program: "  \"C:\\Tools\\tag.exe\" ".into(),
            args: vec!["{path}".into()],
        })
        .unwrap();
        assert_eq!(
            c,
            Program::Command {
                program: "C:\\Tools\\tag.exe".into(),
                args: vec!["{path}".into()]
            }
        );
        assert!(
            check(&Program::Command {
                program: " ".into(),
                args: vec![]
            })
            .is_err()
        );
        assert!(
            check(&Program::Command {
                program: "x".into(),
                args: vec![String::new(); MAX_ARGS + 1]
            })
            .is_err()
        );
        assert_eq!(
            check(&Program::Endpoint {
                url: "localhost:1234".into(),
                body: Some("  ".into())
            }),
            Ok(Program::Endpoint {
                url: "http://localhost:1234/".into(),
                body: None
            })
        );
        assert!(
            check(&Program::Endpoint {
                url: "localhost:1234".into(),
                body: Some("{not json".into())
            })
            .is_err()
        );
    }

    #[test]
    fn replies_are_read_and_checked() {
        let r = parse_reply(
            r#"{"text": " A heron. ", "labels": ["Bird", {"label": "Great  Blue Heron", "score": 0.9}, {"label": "bird", "score": 0.5}, "  "]}"#,
            &keep_all(),
        )
        .unwrap();
        assert_eq!(r.text.as_deref(), Some("A heron."));
        let labels: Vec<_> = r
            .labels
            .iter()
            .map(|l| (l.label.as_str(), l.score))
            .collect();
        assert_eq!(labels, [("bird", 1.0), ("great blue heron", 0.9)]);

        let r = parse_reply(r#"{"labels": [{"label": "a", "score": 0.1}, {"label": "b", "score": 0.6}, {"label": "c", "score": 0.8}]}"#, &scoring(Some(0.5), Some(1))).unwrap();
        assert_eq!(r.text, None);
        assert_eq!(r.labels.len(), 1);
        assert_eq!(r.labels[0].label, "c");

        for (bad, says) in [
            ("not json", words::REPLY_NOT_JSON.to_owned()),
            ("[1]", words::REPLY_NOT_OBJECT.to_owned()),
            (r#"{"text": 3}"#, words::REPLY_TEXT.to_owned()),
            (r#"{"labels": "a"}"#, words::REPLY_LABELS.to_owned()),
            (r#"{"labels": ["a", 2]}"#, words::reply_label(2)),
            (
                r#"{"labels": [{"label": "a", "score": 1.5}]}"#,
                words::reply_label(1),
            ),
            (r#"{"labels": [{"score": 0.5}]}"#, words::reply_label(1)),
            (
                r#"{"text": "  ", "labels": []}"#,
                words::REPLY_EMPTY.to_owned(),
            ),
            ("{}", words::REPLY_EMPTY.to_owned()),
        ] {
            assert_eq!(parse_reply(bad, &keep_all()), Err(says), "{bad}");
        }
        let many = format!(r#"{{"labels": [{}]}}"#, vec!["\"a\""; 1001].join(","));
        assert_eq!(
            parse_reply(&many, &keep_all()),
            Err(words::REPLY_TOO_MANY.to_owned())
        );
        let long = format!(r#"{{"text": "{}"}}"#, "x".repeat(5000));
        assert_eq!(
            parse_reply(&long, &keep_all()).unwrap().text.unwrap().len(),
            MAX_TEXT
        );
    }

    #[test]
    fn ollama_answers_are_unwrapped() {
        let generate = r#"{"model": "llava", "response": "{\"text\": \"A dog.\", \"labels\": [\"dog\"]}", "done": true}"#;
        let r = parse_reply(generate, &keep_all()).unwrap();
        assert_eq!(r.text.as_deref(), Some("A dog."));
        assert_eq!(r.labels[0].label, "dog");
        let plain = r#"{"response": "A dog on a beach.", "done": true}"#;
        assert_eq!(
            parse_reply(plain, &keep_all()).unwrap().text.as_deref(),
            Some("A dog on a beach.")
        );
        let chat = r#"{"message": {"role": "assistant", "content": "{\"labels\": [\"cat\"]}"}}"#;
        assert_eq!(
            parse_reply(chat, &keep_all()).unwrap().labels[0].label,
            "cat"
        );
    }

    #[test]
    fn base64_matches_the_standard() {
        for (raw, want) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(raw.as_bytes()), want);
        }
    }

    #[test]
    fn a_template_gets_the_photo_in_every_string() {
        let rgb = RgbImage::new(4, 4);
        let input = Input {
            rgb: &rgb,
            path: Some(Path::new("/photos/a b.jpg")),
            name: "a b.jpg",
            title: "Bald eagle {path}",
        };
        let body = request_body(
            Some(
                r#"{"model": "llava", "images": ["{image}"], "prompt": "Name {name} at {path}", "about": "This is a {title}."}"#,
            ),
            &input,
        )
        .unwrap();
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["model"], "llava");
        assert_eq!(v["prompt"], "Name a b.jpg at /photos/a b.jpg");
        // The title goes in as typed, braces and all.
        assert_eq!(v["about"], "This is a Bald eagle {path}.");
        assert!(
            v["images"][0].as_str().unwrap().starts_with("/9j/"),
            "a base64 JPEG"
        );
        let plain: Value = serde_json::from_str(&request_body(None, &input).unwrap()).unwrap();
        assert_eq!(plain["name"], "a b.jpg");
        assert_eq!(plain["title"], "Bald eagle {path}");
        assert!(plain["image"].as_str().unwrap().starts_with("/9j/"));
    }

    #[test]
    fn an_argument_stays_one_argument() {
        let rgb = RgbImage::new(4, 4);
        let input = Input {
            rgb: &rgb,
            path: Some(Path::new("C:/My Photos/a; rm -rf b.jpg")),
            name: "x",
            title: "Owl; at {image}",
        };
        let mut temp = None;
        assert_eq!(
            fill_arg("--file={path}", &input, &mut temp).unwrap(),
            OsString::from("--file=C:/My Photos/a; rm -rf b.jpg")
        );
        assert_eq!(
            fill_arg("--title={title}", &input, &mut temp).unwrap(),
            OsString::from("--title=Owl; at {image}")
        );
        assert!(temp.is_none(), "no picture written when none is asked for");
        let image = fill_arg("{image}", &input, &mut temp).unwrap();
        let file = PathBuf::from(&image);
        assert!(file.is_file());
        drop(temp);
        assert!(!file.exists(), "the picture goes when the run ends");
        let none = Input {
            rgb: &rgb,
            path: None,
            name: "x",
            title: "",
        };
        assert!(fill_arg("{path}", &none, &mut None).is_err());
    }
}

/// A small HTTP server on 127.0.0.1 for tests: it records each request and
/// answers it with what the handler gives.
#[cfg(test)]
pub mod test_server {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    /// What a handler answers: status, extra headers, body.
    pub type Answer = (u16, Vec<(String, String)>, String);
    type Handler = dyn Fn(&str, &str) -> Answer + Send + Sync;

    pub struct Server {
        pub url: String,
        /// (path, body) of every request, in order.
        pub seen: Arc<Mutex<Vec<(String, String)>>>,
        stop: Arc<AtomicBool>,
        port: u16,
        thread: Option<JoinHandle<()>>,
    }

    impl Server {
        pub fn start(handler: impl Fn(&str, &str) -> Answer + Send + Sync + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let seen = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let handler: Arc<Handler> = Arc::new(handler);
            let thread = {
                let seen = Arc::clone(&seen);
                let stop = Arc::clone(&stop);
                std::thread::spawn(move || {
                    for conn in listener.incoming() {
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        if let Ok(conn) = conn {
                            let handler = Arc::clone(&handler);
                            let seen = Arc::clone(&seen);
                            std::thread::spawn(move || serve(conn, &*handler, &seen));
                        }
                    }
                })
            };
            Self {
                url: format!("http://127.0.0.1:{port}"),
                seen,
                stop,
                port,
                thread: Some(thread),
            }
        }

        pub fn hits(&self) -> usize {
            self.seen.lock().unwrap().len()
        }
    }

    fn serve(conn: TcpStream, handler: &Handler, seen: &Mutex<Vec<(String, String)>>) {
        let mut reader = BufReader::new(conn.try_clone().unwrap());
        let mut first = String::new();
        if reader.read_line(&mut first).is_err() {
            return;
        }
        let path = first.split_whitespace().nth(1).unwrap_or("").to_owned();
        let mut length = 0usize;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':')
                && k.eq_ignore_ascii_case("content-length")
            {
                length = v.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0; length];
        let _ = reader.read_exact(&mut body);
        let body = String::from_utf8_lossy(&body).into_owned();
        seen.lock().unwrap().push((path.clone(), body.clone()));
        let (status, headers, reply) = handler(&path, &body);
        let mut out = format!(
            "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
            reply.len()
        );
        for (k, v) in headers {
            out.push_str(&format!("{k}: {v}\r\n"));
        }
        out.push_str("\r\n");
        out.push_str(&reply);
        let mut conn = conn;
        let _ = conn.write_all(out.as_bytes());
        let _ = conn.flush();
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            let _ = TcpStream::connect(("127.0.0.1", self.port));
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    /// A handler that always answers 200 with `body`.
    pub fn ok(body: &str) -> impl Fn(&str, &str) -> Answer + Send + Sync + 'static {
        let body = body.to_owned();
        move |_, _| (200, Vec::new(), body.clone())
    }
}

#[cfg(test)]
mod endpoint_tests {
    use super::test_server::{Server, ok};
    use super::*;

    fn input(rgb: &RgbImage) -> Input<'_> {
        Input {
            rgb,
            path: Some(Path::new("/photos/heron.jpg")),
            name: "heron.jpg",
            title: "",
        }
    }

    fn endpoint(url: &str, body: Option<&str>) -> Program {
        Program::Endpoint {
            url: url.to_owned(),
            body: body.map(str::to_owned),
        }
    }

    fn ten() -> Deadline {
        Deadline::after(Duration::from_secs(10))
    }

    #[test]
    fn an_endpoint_gets_the_photo_and_its_reply_is_read() {
        let server = Server::start(ok(r#"{"text": "A heron.", "labels": ["bird"]}"#));
        let rgb = RgbImage::new(8, 8);
        let r = run(
            &endpoint(&format!("{}/tag", server.url), None),
            &input(&rgb),
            &ten(),
            &scoring(None, None),
        )
        .unwrap();
        assert_eq!(r.text.as_deref(), Some("A heron."));
        assert_eq!(r.labels[0].label, "bird");
        let seen = server.seen.lock().unwrap().clone();
        assert_eq!(seen[0].0, "/tag");
        let sent: Value = serde_json::from_str(&seen[0].1).unwrap();
        assert_eq!(sent["name"], "heron.jpg");
        assert!(sent["image"].as_str().unwrap().starts_with("/9j/"));
    }

    #[test]
    fn a_redirect_is_not_followed() {
        let elsewhere = Server::start(ok(r#"{"text": "should not be asked"}"#));
        let to = format!("{}/x", elsewhere.url);
        let server = Server::start(move |_, _| {
            (
                302,
                vec![("Location".to_owned(), to.clone())],
                String::new(),
            )
        });
        let rgb = RgbImage::new(8, 8);
        let e = run(
            &endpoint(&server.url, None),
            &input(&rgb),
            &ten(),
            &scoring(None, None),
        )
        .unwrap_err();
        assert_eq!(e, Failure::Failed(words::ENDPOINT_REDIRECT.to_owned()));
        assert_eq!(server.hits(), 1);
        assert_eq!(elsewhere.hits(), 0, "the redirect's target is never asked");
    }

    #[test]
    fn errors_say_what_the_address_answered() {
        let server = Server::start(|_, _| (500, Vec::new(), "model not found".to_owned()));
        let rgb = RgbImage::new(8, 8);
        let e = run(
            &endpoint(&server.url, None),
            &input(&rgb),
            &ten(),
            &scoring(None, None),
        )
        .unwrap_err();
        assert_eq!(
            e,
            Failure::Failed(words::endpoint_status(500, "model not found"))
        );
        let far = run(
            &endpoint("http://example.com/", None),
            &input(&rgb),
            &ten(),
            &scoring(None, None),
        )
        .unwrap_err();
        assert!(matches!(far, Failure::Failed(m) if m.contains("not this computer")));
    }

    #[test]
    fn an_ollama_shaped_request_and_answer_work() {
        let server = Server::start(ok(
            r#"{"model":"llava","created_at":"x","response":"{\"text\": \"A heron.\", \"labels\": [{\"label\": \"bird\", \"score\": 0.8}]}","done":true}"#,
        ));
        let rgb = RgbImage::new(8, 8);
        let template = r#"{"model": "llava", "prompt": "Describe it as JSON.", "images": ["{image}"], "stream": false, "format": "json"}"#;
        let r = run(
            &endpoint(&format!("{}/api/generate", server.url), Some(template)),
            &input(&rgb),
            &ten(),
            &scoring(None, None),
        )
        .unwrap();
        assert_eq!(r.text.as_deref(), Some("A heron."));
        assert!((r.labels[0].score - 0.8).abs() < 1e-6);
        let sent: Value = serde_json::from_str(&server.seen.lock().unwrap()[0].1).unwrap();
        assert_eq!(sent["model"], "llava");
        assert_eq!(sent["stream"], false);
        assert!(sent["images"][0].as_str().unwrap().starts_with("/9j/"));
    }

    #[test]
    fn a_slow_address_times_out_by_the_deadline() {
        let server = Server::start(|_, _| {
            std::thread::sleep(Duration::from_secs(2));
            (200, Vec::new(), "{}".to_owned())
        });
        let rgb = RgbImage::new(8, 8);
        let start = std::time::Instant::now();
        let e = run(
            &endpoint(&server.url, None),
            &input(&rgb),
            &Deadline::after(Duration::from_millis(300)),
            &scoring(None, None),
        )
        .unwrap_err();
        assert_eq!(e, Failure::Timeout);
        assert!(start.elapsed() < Duration::from_millis(1500));
    }
}
