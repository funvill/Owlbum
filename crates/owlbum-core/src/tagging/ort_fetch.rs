//! Downloading ONNX Runtime when it is missing (docs/07-tagging.md,
//! "Downloading the runtime"). Only after the user asks: the tagging bar
//! offers it when the library was not found.
//!
//! The library comes from the same place, at the same version, as the one
//! the installer bundles (`scripts/fetch-ort.mjs`): Microsoft's NuGet
//! package. The package is about 160 MB and the library in it 17 MB, so
//! only the parts needed are fetched, with byte ranges: the zip's
//! directory, then the library and its two licence texts. The library is
//! checked against the size and SHA-256 compiled in (the same values as
//! the script's) before it is put in `<app data>/runtime`, where tagging
//! looks for it.

use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::download::{Fetch, MAX_REDIRECTS, Outcome, Response};
use super::hosts;
use super::onnx::LIBRARY_FILE;
use crate::text::tagging as words;

/// The folder of the app data folder the downloaded library goes in.
pub const RUNTIME_DIR: &str = "runtime";

/// What to fetch and how to check it.
#[derive(Debug, Clone, Copy)]
pub struct Pin {
    pub version: &'static str,
    pub url: &'static str,
    /// The library inside the package.
    pub entry: &'static str,
    pub library_sha256: &'static str,
    pub library_bytes: u64,
    /// Texts inside the package -> their names beside the library.
    pub texts: &'static [(&'static str, &'static str)],
}

/// The package's own SHA-256, as `scripts/fetch-ort.mjs` has it. Only the
/// parts are fetched, so the library is checked by its own hash instead.
pub const PACKAGE_SHA256: &str = "6871ccbc97f3d5bdb4095a1dcec33aa78d56f6ed8de5980ef5fa1d9f2e7c679a";

/// The texts beside the library, on every platform.
const TEXTS: &[(&str, &str)] = &[
    ("LICENSE", "onnxruntime-LICENSE.txt"),
    ("ThirdPartyNotices.txt", "onnxruntime-ThirdPartyNotices.txt"),
];

/// ONNX Runtime 1.31.1 for Windows x64, as `scripts/fetch-ort.mjs` pins it
/// (a test checks the two agree).
pub const WINDOWS_PIN: Pin = Pin {
    version: "1.31.1",
    url: "https://www.nuget.org/api/v2/package/Microsoft.ML.OnnxRuntime/1.31.1",
    entry: "runtimes/win-x64/native/onnxruntime.dll",
    library_sha256: "cb2fa518b18356617f6f9f460c012501da2819ec7e5c1d80bd8f5de20492db0c",
    library_bytes: 17_253_728,
    texts: TEXTS,
};

/// ONNX Runtime 1.31.1 for Linux x64, from the same package.
pub const LINUX_PIN: Pin = Pin {
    entry: "runtimes/linux-x64/native/libonnxruntime.so",
    library_sha256: "a96f132e5eb5ca04e23a7d2fc1078fb95aa591e8d71d0f237702ece3a1e0f4ea",
    library_bytes: 29_345_384,
    ..WINDOWS_PIN
};

/// The library for this platform, saved as [`LIBRARY_FILE`].
pub const PIN: Pin = if cfg!(windows) {
    WINDOWS_PIN
} else {
    LINUX_PIN
};

/// The end of a zip: its last record and the longest comment it may have.
const EOCD_SEARCH: u64 = 22 + 65_535;

/// One runtime download.
pub struct RuntimeJob<'a> {
    pub pin: &'a Pin,
    /// `<app data>/runtime`.
    pub dir: &'a Path,
    pub fetch: &'a dyn Fetch,
    pub cancel: &'a AtomicBool,
    /// Called with `(received, total)` as the library's bytes arrive.
    pub progress: &'a mut dyn FnMut(u64, u64),
    /// No byte for this long fails the download.
    pub stall: Duration,
}

/// Where a file is inside the zip.
#[derive(Debug, Clone, Copy)]
struct Entry {
    method: u16,
    compressed: u64,
    size: u64,
    local: u64,
}

/// What every request needs.
#[derive(Clone, Copy)]
struct Net<'a> {
    pin: &'a Pin,
    fetch: &'a dyn Fetch,
    cancel: &'a AtomicBool,
    stall: Duration,
}

type Step<T> = Result<T, Outcome>;

fn failed<T>(reason: impl Into<String>) -> Step<T> {
    Err(Outcome::Failed(reason.into()))
}

/// Downloads and checks the library and its texts into `job.dir`.
pub fn fetch_runtime(job: &mut RuntimeJob<'_>) -> Outcome {
    match run(job) {
        Ok(()) => Outcome::Done,
        Err(o) => o,
    }
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn run(job: &mut RuntimeJob<'_>) -> Step<()> {
    let net = Net {
        pin: job.pin,
        fetch: job.fetch,
        cancel: job.cancel,
        stall: job.stall,
    };
    (job.progress)(0, job.pin.library_bytes);
    let total = package_size(net)?;
    let tail_len = total.min(EOCD_SEARCH);
    let tail = read_range(net, total - tail_len, tail_len, &mut |_| {})?;
    let directory = directory(net, &tail, total - tail_len)?;
    let mut wanted = vec![(find(&directory, job.pin.entry)?, LIBRARY_FILE)];
    for (name, file) in job.pin.texts {
        wanted.push((find(&directory, name)?, *file));
    }
    let all: u64 = wanted.iter().map(|(e, _)| e.compressed).sum();
    let mut got = 0u64;
    let progress = &mut *job.progress;
    let mut files = Vec::new();
    for (e, file) in wanted {
        let data = read_entry(net, e, &mut |n| {
            got += n;
            progress(got.min(all), all);
        })?;
        files.push((data, file));
    }
    // The library is the first; it must be the pinned one.
    let library = &files[0].0;
    if library.len() as u64 != job.pin.library_bytes || sha256(library) != job.pin.library_sha256 {
        return failed(words::RUNTIME_CHECK_FAILED);
    }
    std::fs::create_dir_all(job.dir).map_err(|e| write_error(job.dir, &e))?;
    for (data, file) in files.iter().skip(1) {
        let path = job.dir.join(file);
        std::fs::write(&path, data).map_err(|e| write_error(&path, &e))?;
    }
    let target = job.dir.join(LIBRARY_FILE);
    let part = job.dir.join(format!("{LIBRARY_FILE}.part"));
    std::fs::write(&part, library).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        write_error(&part, &e)
    })?;
    let _ = std::fs::remove_file(&target);
    std::fs::rename(&part, &target).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        write_error(&target, &e)
    })?;
    Ok(())
}

fn write_error(path: &Path, e: &std::io::Error) -> Outcome {
    let full = e.kind() == std::io::ErrorKind::StorageFull
        || matches!(e.raw_os_error(), Some(28 | 39 | 112));
    let shown = path.display().to_string();
    Outcome::Failed(if full {
        words::disk_full(&shown)
    } else {
        words::write_failed(&shown, &e.to_string())
    })
}

/// GETs `url` from byte `from` on, following redirects by hand; every hop
/// must be a NuGet host.
fn get(job: Net<'_>, from: u64) -> Step<Response> {
    let mut url = job.pin.url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        if job.cancel.load(Ordering::Relaxed) {
            return Err(Outcome::Cancelled);
        }
        if let Err(host) = hosts::nuget(&url) {
            return failed(words::host_not_allowed(&host));
        }
        let res = job
            .fetch
            .get(&url, Some(from))
            .map_err(|_| Outcome::Failed(words::RUNTIME_UNREACHABLE.to_owned()))?;
        if matches!(res.status, 301 | 302 | 303 | 307 | 308) {
            let Some(location) = res.header("location") else {
                return failed(words::RUNTIME_BAD_ANSWER);
            };
            url = hosts::resolve(&url, location);
            continue;
        }
        if res.status != 206 {
            return failed(words::runtime_bad_status(res.status));
        }
        // The part must start where it was asked to.
        let starts = content_range(&res).map(|(s, _)| s);
        if starts != Some(from) {
            return failed(words::RUNTIME_BAD_ANSWER);
        }
        return Ok(res);
    }
    failed(words::RUNTIME_BAD_ANSWER)
}

/// `Content-Range: bytes <start>-<end>/<total>` as `(start, total)`.
fn content_range(res: &Response) -> Option<(u64, u64)> {
    let v = res.header("content-range")?.strip_prefix("bytes ")?;
    let (range, total) = v.split_once('/')?;
    let start = range.split('-').next()?.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()?))
}

/// The package's size, from the first ranged answer.
fn package_size(job: Net<'_>) -> Step<u64> {
    let res = get(job, 0)?;
    match content_range(&res) {
        Some((_, total)) if total > 22 => Ok(total),
        _ => failed(words::RUNTIME_BAD_ANSWER),
    }
}

/// `len` bytes of the package from `from` on.
fn read_range(job: Net<'_>, from: u64, len: u64, on: &mut dyn FnMut(u64)) -> Step<Vec<u8>> {
    let res = get(job, from)?;
    read_body(job, res.body, len, on)
}

/// Reads exactly `len` bytes of a body, on a thread of its own so that a
/// stall and a cancel are noticed while a read is blocked. The rest of the
/// body is left unread.
fn read_body(
    job: Net<'_>,
    mut body: Box<dyn Read + Send>,
    len: u64,
    on: &mut dyn FnMut(u64),
) -> Step<Vec<u8>> {
    let (tx, rx) = mpsc::sync_channel::<std::io::Result<Vec<u8>>>(4);
    let want = len;
    std::thread::Builder::new()
        .name("owlbum-runtime-body".into())
        .spawn(move || {
            let mut left = want;
            let mut buf = vec![0u8; 256 * 1024];
            while left > 0 {
                let n = usize::try_from(left.min(buf.len() as u64)).unwrap_or(buf.len());
                match body.read(&mut buf[..n]) {
                    Ok(0) => break,
                    Ok(n) => {
                        left -= n as u64;
                        if tx.send(Ok(buf[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        break;
                    }
                }
            }
        })
        .map_err(|e| Outcome::Failed(e.to_string()))?;
    let slice = Duration::from_millis(100).min(job.stall);
    let mut quiet = Duration::ZERO;
    let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    while (out.len() as u64) < len {
        if job.cancel.load(Ordering::Relaxed) {
            return Err(Outcome::Cancelled);
        }
        match rx.recv_timeout(slice) {
            Ok(Ok(chunk)) => {
                quiet = Duration::ZERO;
                on(chunk.len() as u64);
                out.extend_from_slice(&chunk);
            }
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::TimedOut => {
                return failed(words::STALLED);
            }
            Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                return failed(words::RUNTIME_CUT_SHORT);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                quiet += slice;
                if quiet >= job.stall {
                    return failed(words::STALLED);
                }
            }
        }
    }
    Ok(out)
}

fn le16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The zip's central directory, from the tail read at `tail_at` (read
/// again when it starts before the tail).
fn directory(job: Net<'_>, tail: &[u8], tail_at: u64) -> Step<Vec<u8>> {
    let bad = || Outcome::Failed(words::RUNTIME_BAD_PACKAGE.to_owned());
    let eocd = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| le32(tail, i) == Some(0x0605_4b50))
        .ok_or_else(bad)?;
    let size = u64::from(le32(tail, eocd + 12).ok_or_else(bad)?);
    let offset = u64::from(le32(tail, eocd + 16).ok_or_else(bad)?);
    if offset >= tail_at {
        let start = usize::try_from(offset - tail_at).map_err(|_| bad())?;
        let end = start + usize::try_from(size).map_err(|_| bad())?;
        return tail.get(start..end).map(<[u8]>::to_vec).ok_or_else(bad);
    }
    read_range(job, offset, size, &mut |_| {})
}

/// The entry named `name` in the central directory.
fn find(directory: &[u8], name: &str) -> Step<Entry> {
    let bad = || Outcome::Failed(words::RUNTIME_BAD_PACKAGE.to_owned());
    let mut at = 0usize;
    while at + 46 <= directory.len() {
        if le32(directory, at) != Some(0x0201_4b50) {
            return Err(bad());
        }
        let method = le16(directory, at + 10).ok_or_else(bad)?;
        let compressed = u64::from(le32(directory, at + 20).ok_or_else(bad)?);
        let size = u64::from(le32(directory, at + 24).ok_or_else(bad)?);
        let name_len = usize::from(le16(directory, at + 28).ok_or_else(bad)?);
        let extra_len = usize::from(le16(directory, at + 30).ok_or_else(bad)?);
        let comment_len = usize::from(le16(directory, at + 32).ok_or_else(bad)?);
        let local = u64::from(le32(directory, at + 42).ok_or_else(bad)?);
        let entry = directory.get(at + 46..at + 46 + name_len).ok_or_else(bad)?;
        if entry == name.as_bytes() {
            return Ok(Entry {
                method,
                compressed,
                size,
                local,
            });
        }
        at += 46 + name_len + extra_len + comment_len;
    }
    failed(words::runtime_missing_entry(name))
}

/// One entry's bytes, unpacked: its local header is read first, for the
/// length of its name and extra field.
fn read_entry(job: Net<'_>, e: Entry, on: &mut dyn FnMut(u64)) -> Step<Vec<u8>> {
    let bad = || Outcome::Failed(words::RUNTIME_BAD_PACKAGE.to_owned());
    let res = get(job, e.local)?;
    let mut body = res.body;
    let mut head = [0u8; 30];
    body.read_exact(&mut head)
        .map_err(|_| Outcome::Failed(words::RUNTIME_CUT_SHORT.to_owned()))?;
    if le32(&head, 0) != Some(0x0403_4b50) {
        return Err(bad());
    }
    let skip =
        u64::from(le16(&head, 26).ok_or_else(bad)?) + u64::from(le16(&head, 28).ok_or_else(bad)?);
    std::io::copy(&mut body.by_ref().take(skip), &mut std::io::sink())
        .map_err(|_| Outcome::Failed(words::RUNTIME_CUT_SHORT.to_owned()))?;
    let data = read_body(job, body, e.compressed, on)?;
    let limit = usize::try_from(e.size).map_err(|_| bad())?;
    let out = match e.method {
        0 => data,
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(&data, limit).map_err(|_| bad())?,
        _ => return Err(bad()),
    };
    if out.len() as u64 != e.size {
        return Err(bad());
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests;
