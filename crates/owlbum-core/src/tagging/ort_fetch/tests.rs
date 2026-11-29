//! Runtime download tests, against a fake NuGet that serves a small zip in
//! byte ranges. Nothing here touches the network except the one opt-in
//! test at the end.

use std::sync::Mutex;

use tempfile::TempDir;

use super::*;
use crate::tagging::download::FetchError;

pub(crate) const LIBRARY: &[u8] =
    b"pretend this is onnxruntime.dll, compressible compressible compressible";

pub(crate) fn sha(bytes: &[u8]) -> String {
    sha256(bytes)
}

/// One zip entry: (name, bytes, deflated).
fn zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data, deflate) in entries {
        let local = u32::try_from(out.len()).unwrap();
        let packed = if *deflate {
            miniz_oxide::deflate::compress_to_vec(data, 6)
        } else {
            data.to_vec()
        };
        let method: u16 = if *deflate { 8 } else { 0 };
        let len = |n: usize| u32::try_from(n).unwrap().to_le_bytes();
        // Local header, with an extra field the central one lacks.
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&[20, 0, 0, 0]);
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&len(packed.len()));
        out.extend_from_slice(&len(data.len()));
        out.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&[0xAA; 4]);
        out.extend_from_slice(&packed);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&[0; 8]);
        central.extend_from_slice(&len(packed.len()));
        central.extend_from_slice(&len(data.len()));
        central.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
        central.extend_from_slice(&[0; 12]);
        central.extend_from_slice(&local.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let at = u32::try_from(out.len()).unwrap();
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 6]);
    out.extend_from_slice(&u16::try_from(entries.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&u32::try_from(central.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

fn package() -> Vec<u8> {
    zip(&[
        ("[Content_Types].xml", b"<Types/>", false),
        ("LICENSE", b"MIT licence text", false),
        // The library under this platform's name, as the real pin asks.
        (PIN.entry, LIBRARY, true),
        ("ThirdPartyNotices.txt", b"notices", true),
    ])
}

const START: &str = "https://www.nuget.org/api/v2/package/Microsoft.ML.OnnxRuntime/9.9.9";
const CDN: &str = "https://globalcdn.nuget.org/packages/microsoft.ml.onnxruntime.9.9.9.nupkg";

/// The test's pin: the real one's names, with the fake library's hash.
pub(crate) fn pin(library_sha256: &'static str) -> Pin {
    Pin {
        version: "9.9.9",
        url: START,
        entry: PIN.entry,
        library_sha256,
        library_bytes: LIBRARY.len() as u64,
        texts: PIN.texts,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Good,
    /// Redirects somewhere that is not NuGet.
    ElsewhereRedirect,
    /// Ignores ranges and sends the whole file.
    NoRanges,
    Offline,
}

pub(crate) struct FakeNuget {
    bytes: Vec<u8>,
    mode: Mode,
    log: Mutex<Vec<(String, Option<u64>)>>,
}

impl Fetch for FakeNuget {
    fn get(&self, url: &str, from: Option<u64>) -> Result<Response, FetchError> {
        self.log.lock().unwrap().push((url.to_owned(), from));
        if self.mode == Mode::Offline {
            return Err(FetchError::Unreachable("offline".into()));
        }
        if url == START {
            let to = if self.mode == Mode::ElsewhereRedirect {
                "https://example.com/x.nupkg"
            } else {
                CDN
            };
            return Ok(Response {
                status: 302,
                headers: vec![("location".into(), to.into())],
                body: Box::new(std::io::empty()),
            });
        }
        assert_eq!(url, CDN);
        let total = self.bytes.len() as u64;
        if self.mode == Mode::NoRanges {
            return Ok(Response {
                status: 200,
                headers: vec![],
                body: Box::new(std::io::Cursor::new(self.bytes.clone())),
            });
        }
        let from = from.unwrap_or(0);
        let rest = self.bytes[usize::try_from(from).unwrap()..].to_vec();
        Ok(Response {
            status: 206,
            headers: vec![(
                "content-range".into(),
                format!("bytes {from}-{}/{total}", total - 1),
            )],
            body: Box::new(std::io::Cursor::new(rest)),
        })
    }
}

pub(crate) fn fake(mode: Mode) -> FakeNuget {
    FakeNuget {
        bytes: package(),
        mode,
        log: Mutex::new(Vec::new()),
    }
}

fn fetch(fetch: &FakeNuget, pin: &Pin, dir: &Path, cancel: bool) -> (Outcome, Vec<(u64, u64)>) {
    let cancel = AtomicBool::new(cancel);
    let mut seen = Vec::new();
    let outcome = fetch_runtime(&mut RuntimeJob {
        pin,
        dir,
        fetch,
        cancel: &cancel,
        progress: &mut |r, t| seen.push((r, t)),
        stall: Duration::from_secs(5),
    });
    (outcome, seen)
}

pub(crate) fn leaked(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn the_library_and_its_texts_are_fetched_in_parts_and_checked() {
    let dir = TempDir::new().unwrap();
    let runtime = dir.path().join(RUNTIME_DIR);
    let nuget = fake(Mode::Good);
    let pin = pin(leaked(sha(LIBRARY)));
    let (outcome, seen) = fetch(&nuget, &pin, &runtime, false);
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(std::fs::read(runtime.join(LIBRARY_FILE)).unwrap(), LIBRARY);
    assert_eq!(
        std::fs::read(runtime.join("onnxruntime-LICENSE.txt")).unwrap(),
        b"MIT licence text"
    );
    assert_eq!(
        std::fs::read(runtime.join("onnxruntime-ThirdPartyNotices.txt")).unwrap(),
        b"notices"
    );
    assert!(!runtime.join(format!("{LIBRARY_FILE}.part")).exists());
    // Progress ends at its total.
    let (r, t) = *seen.last().unwrap();
    assert_eq!(r, t);
    // Every request was a range.
    assert!(
        nuget
            .log
            .lock()
            .unwrap()
            .iter()
            .all(|(_, from)| from.is_some())
    );
}

#[test]
fn a_library_with_the_wrong_hash_is_not_kept() {
    let dir = TempDir::new().unwrap();
    let pin = pin("0000000000000000000000000000000000000000000000000000000000000000");
    let (outcome, _) = fetch(&fake(Mode::Good), &pin, dir.path(), false);
    assert_eq!(outcome, Outcome::Failed(words::RUNTIME_CHECK_FAILED.into()));
    assert!(!dir.path().join(LIBRARY_FILE).exists());
}

#[test]
fn only_nuget_hosts_are_followed() {
    let dir = TempDir::new().unwrap();
    let pin = pin(leaked(sha(LIBRARY)));
    let nuget = fake(Mode::ElsewhereRedirect);
    let (outcome, _) = fetch(&nuget, &pin, dir.path(), false);
    assert_eq!(
        outcome,
        Outcome::Failed(words::host_not_allowed("example.com"))
    );
    assert_eq!(
        nuget.log.lock().unwrap().len(),
        1,
        "example.com was never asked"
    );
}

#[test]
fn a_server_without_ranges_offline_or_cancelled_fails_cleanly() {
    let dir = TempDir::new().unwrap();
    let pin = pin(leaked(sha(LIBRARY)));
    let (outcome, _) = fetch(&fake(Mode::NoRanges), &pin, dir.path(), false);
    assert_eq!(outcome, Outcome::Failed(words::runtime_bad_status(200)));
    let (outcome, _) = fetch(&fake(Mode::Offline), &pin, dir.path(), false);
    assert_eq!(outcome, Outcome::Failed(words::RUNTIME_UNREACHABLE.into()));
    let (outcome, _) = fetch(&fake(Mode::Good), &pin, dir.path(), true);
    assert_eq!(outcome, Outcome::Cancelled);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn the_pin_is_the_one_the_installer_script_uses() {
    let script = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/fetch-ort.mjs"),
    )
    .unwrap();
    let script = script.replace("\r\n", "\n");
    let mut needles = vec![
        format!("const VERSION = \"{}\";", PIN.version),
        format!("const PACKAGE_SHA256 = \"{PACKAGE_SHA256}\";"),
    ];
    for pin in [WINDOWS_PIN, LINUX_PIN] {
        assert_eq!(pin.version, PIN.version);
        let file = pin.entry.rsplit('/').next().unwrap();
        needles.push(format!(
            "    file: \"{file}\",\n    entry: \"{}\",\n    sha256: \"{}\",\n    bytes: {},\n",
            pin.entry, pin.library_sha256, pin.library_bytes
        ));
    }
    for needle in needles {
        assert!(script.contains(&needle), "fetch-ort.mjs lacks {needle}");
    }
    assert!(PIN.entry.ends_with(&format!("/{LIBRARY_FILE}")));
    assert!(
        script.contains("https://www.nuget.org/api/v2/package/Microsoft.ML.OnnxRuntime/${VERSION}")
    );
    assert_eq!(
        PIN.url,
        format!(
            "https://www.nuget.org/api/v2/package/Microsoft.ML.OnnxRuntime/{}",
            PIN.version
        )
    );
}

/// The real download, opt in: `OWLBUM_NETWORK_TESTS=1 cargo test -p
/// owlbum-core --lib ort_fetch::tests::the_real_runtime -- --ignored`.
/// Into a temporary folder, deleted afterwards.
#[test]
#[ignore = "downloads about 8 MB from NuGet"]
fn the_real_runtime_downloads_and_passes_its_check() {
    if std::env::var_os("OWLBUM_NETWORK_TESTS").is_none() {
        return;
    }
    let dir = TempDir::new().unwrap();
    let fetch = crate::tagging::download::HttpFetch::new();
    let cancel = AtomicBool::new(false);
    let mut last = (0, 0);
    let outcome = fetch_runtime(&mut RuntimeJob {
        pin: &PIN,
        dir: dir.path(),
        fetch: &fetch,
        cancel: &cancel,
        progress: &mut |r, t| last = (r, t),
        stall: Duration::from_secs(60),
    });
    assert_eq!(outcome, Outcome::Done);
    let library = dir.path().join(LIBRARY_FILE);
    assert_eq!(
        std::fs::metadata(&library).unwrap().len(),
        PIN.library_bytes
    );
    println!("fetched {} of {} compressed bytes", last.0, last.1);
}
