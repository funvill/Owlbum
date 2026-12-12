//! The update rules (docs/08-desktop-and-release.md, "Updates"): when the
//! quiet check runs, the states the shell's updater moves through, the
//! feed address and the words of a failure. The shell drives
//! `tauri-plugin-updater`; everything here is plain data so it is tested
//! without a network.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Event;
use crate::appdata::Settings;

/// The update feed, written by the release workflow.
pub const FEED_URL: &str = "https://github.com/funvill/Owlbum/releases/latest/download/latest.json";

/// The newest release's page.
pub const RELEASE_PAGE_URL: &str = "https://github.com/funvill/Owlbum/releases/latest";

/// Replaces the feed address for one run.
pub const FEED_VAR: &str = "OWLBUM_UPDATE_FEED";

/// Any non-empty value stops the quiet check for one run.
pub const NO_CHECK_VAR: &str = "OWLBUM_NO_UPDATE_CHECK";

/// The quiet check runs this long after `app_startup`.
pub const QUIET_DELAY_MS: u64 = 10_000;

/// Then the rule is tested again this often while Owlbum stays open.
pub const QUIET_EVERY_MS: u64 = 6 * 60 * 60 * 1000;

/// A quiet check runs at most once in this long.
pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// The release notes of one version.
pub fn release_notes_url(version: &str) -> String {
    format!("https://github.com/funvill/Owlbum/releases/tag/v{version}")
}

/// The updater's state (docs/08, "States").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStateKind {
    /// A development build, or the updater is not set up (no public key).
    Unavailable,
    /// Nothing in progress.
    Idle,
    /// A check is running.
    Checking,
    /// A newer version was found and offered.
    Available,
    /// The installer is downloading.
    Downloading,
    /// The installer is downloaded and verified.
    Ready,
    /// Owlbum is closing to install.
    Installing,
}

/// The `update_state` event, also the reply of `app_update_state`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct UpdateState {
    pub state: UpdateStateKind,
    /// The offered version, from `available` on.
    pub version: Option<String>,
    /// The download's rounded percentage while `downloading`.
    pub percent: Option<u8>,
}

impl Event for UpdateState {
    const NAME: &'static str = "update_state";
}

/// What a check, a download or an install came to, for the page's
/// dialog (docs/08, "Messages"). Sent as `update_message`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateMessage {
    /// A newer version: Download, Release notes, Later.
    Found { latest: String, current: String },
    /// A manual check found nothing newer.
    UpToDate { current: String },
    /// A manual check failed.
    CheckFailed { reason: String },
    /// A development build asked.
    DevBuild,
    /// No public key: Open the release page, Close.
    NotSetUp,
    /// The download failed: Try again, Close.
    DownloadFailed { reason: String },
    /// The installer is ready: Restart now, Later. `on_close`: after Later
    /// it installs when Owlbum closes ([`installs_on_close`]); otherwise
    /// closing Owlbum loses the download.
    Downloaded { version: String, on_close: bool },
    /// Something stops the install before anything closes.
    CannotInstall { problem: String },
    /// A Linux `.deb` installs through `pkexec`, which asks for an
    /// administrator password: said before anything closes. Continue,
    /// Cancel.
    AdminPassword,
    /// The install failed.
    InstallFailed { reason: String },
}

impl Event for UpdateMessage {
    const NAME: &'static str = "update_message";
}

/// Whether the quiet check may run now (docs/08, "When it checks").
/// `set_up` is an installed build with a public key; `env_off` is
/// `OWLBUM_NO_UPDATE_CHECK` set and not empty.
pub fn quiet_allowed(set_up: bool, env_off: bool, settings: &Settings, now_ms: i64) -> bool {
    set_up
        && !env_off
        && settings.updates_auto
        && settings.updates_notice_seen
        && settings
            .updates_last_check
            .is_none_or(|last| last > now_ms || now_ms - last >= DAY_MS)
}

/// Whether an environment value turns something off: any non-empty value.
pub fn env_set(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|v| !v.is_empty())
}

/// The feed address for this run: `OWLBUM_UPDATE_FEED` when set, else
/// [`FEED_URL`]. A release build accepts only `https://`; a development
/// build also `http://127.0.0.1`. An address that is refused answers why.
pub fn feed(over: Option<&str>, dev: bool) -> Result<String, String> {
    let Some(url) = over.map(str::trim).filter(|u| !u.is_empty()) else {
        return Ok(FEED_URL.to_owned());
    };
    let local = url.starts_with("http://127.0.0.1:") || url.starts_with("http://127.0.0.1/");
    if url.starts_with("https://") || (dev && local) {
        Ok(url.to_owned())
    } else {
        Err(format!("{FEED_VAR} must be an https:// address: {url}"))
    }
}

/// The words of an error for a message: its first non-empty line,
/// trimmed, at most 300 characters.
pub fn reason(error: &str) -> String {
    let line = error
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("unknown error");
    line.chars().take(300).collect()
}

/// Whether `latest` is newer than `current`: an older or equal version is
/// never offered.
pub fn is_newer(latest: &str, current: &str) -> bool {
    super::whats_new::compare(latest, current) == std::cmp::Ordering::Greater
}

/// The taskbar's progress for a state (issue 178): the download's
/// percentage while `downloading`, none otherwise (the bar is cleared).
pub fn taskbar_percent(state: &UpdateState) -> Option<u8> {
    (state.state == UpdateStateKind::Downloading).then(|| state.percent.unwrap_or(0).min(100))
}

/// What the feed answered when the updater found no release there, asked
/// again (issue 178): the plugin reports every answer that is not a
/// success as "no release". 404 (and 410) means nothing is published yet,
/// so up to date; any other failure status is a failed check. A success
/// now means the feed changed in between: up to date until the next check.
///
/// # Errors
///
/// The words of a failed check for any other status.
pub fn feed_status(status: u16) -> Result<(), String> {
    match status {
        200..=299 | 404 | 410 => Ok(()),
        _ => Err(format!("The update server answered HTTP {status}.")),
    }
}

/// The file in the app data folder that tells the next start an install
/// failed (issue 178). It holds the reason, one line.
pub const INSTALL_FAILED_FILE: &str = "update-install-failed.txt";

/// Records that the install failed, for the copy that starts next. Best
/// effort: the log has the reason too.
pub fn record_install_failed(data_dir: &std::path::Path, reason: &str) {
    let _ = std::fs::write(data_dir.join(INSTALL_FAILED_FILE), self::reason(reason));
}

/// Takes the failed install's reason recorded by the copy before, once.
pub fn take_install_failed(data_dir: &std::path::Path) -> Option<String> {
    let path = data_dir.join(INSTALL_FAILED_FILE);
    let text = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    Some(reason(&text))
}

/// How this copy of Owlbum was installed, as far as the install check
/// cares (docs/08, "Install").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Package {
    /// A Linux AppImage: the file that is replaced (`$APPIMAGE`).
    AppImage(std::path::PathBuf),
    /// A Linux `.deb`, installed through `pkexec`.
    Deb,
    /// Anything else (the Windows installer): no check here.
    Other,
}

/// What Restart now must do before anything is closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallCheck {
    /// Close and install.
    Go,
    /// Ask first: the system will ask for an administrator password.
    AskPassword,
    /// "Cannot install", with the problem.
    Cannot(String),
}

/// The install check (docs/08, "Install", issue 178): an AppImage needs
/// its folder writable, a `.deb` needs `pkexec` and asks first.
pub fn install_check(
    package: &Package,
    writable: impl Fn(&std::path::Path) -> bool,
    has_pkexec: bool,
) -> InstallCheck {
    match package {
        Package::AppImage(file) => {
            let folder = file
                .parent()
                .filter(|f| !f.as_os_str().is_empty())
                .unwrap_or_else(|| std::path::Path::new("."));
            if writable(folder) {
                InstallCheck::Go
            } else {
                InstallCheck::Cannot(format!("it cannot write to {}.", folder.display()))
            }
        }
        Package::Deb if has_pkexec => InstallCheck::AskPassword,
        Package::Deb => InstallCheck::Cannot(
            "there is no way to ask for the administrator password (pkexec).".to_owned(),
        ),
        Package::Other => InstallCheck::Go,
    }
}

/// Whether a downloaded update installs by itself when Owlbum closes
/// (docs/08, "Install", issue 324): only an AppImage, which needs no
/// installer window, no password and no second start.
pub fn installs_on_close(package: &Package) -> bool {
    matches!(package, Package::AppImage(_))
}

/// Puts a new AppImage in the old one's place (docs/08, "Install", issue
/// 324). The new file is written in full beside the old one and then takes
/// its name in one step, so a computer that shuts down in between keeps a
/// whole program. The file's name and permissions stay; a link to it is
/// followed.
///
/// # Errors
///
/// The words of what went wrong; the old file is then untouched.
pub fn replace_appimage(file: &std::path::Path, new: &[u8]) -> Result<(), String> {
    use std::io::Write;
    if !new.starts_with(b"\x7fELF") {
        return Err("the downloaded file is not an AppImage.".to_owned());
    }
    let write = || -> std::io::Result<()> {
        let file = std::fs::canonicalize(file)?;
        let permissions = std::fs::metadata(&file)?.permissions();
        let beside = file.with_file_name(format!(".owlbum-update-{}", std::process::id()));
        let written = (|| {
            let mut out = std::fs::File::create(&beside)?;
            out.write_all(new)?;
            out.set_permissions(permissions)?;
            out.sync_all()?;
            drop(out);
            std::fs::rename(&beside, &file)
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&beside);
        }
        written
    };
    write().map_err(|e| format!("{}: {e}", file.display()))
}

/// Whether a new file can be made in `folder`: one is made and removed.
pub fn folder_writable(folder: &std::path::Path) -> bool {
    let probe = folder.join(format!(".owlbum-update-check-{}", std::process::id()));
    let made = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok();
    if made {
        let _ = std::fs::remove_file(&probe);
    }
    made
}

/// Whether a program of that name is in one of the `PATH` folders.
pub fn on_path(program: &str, path: Option<&std::ffi::OsStr>) -> bool {
    path.is_some_and(|p| std::env::split_paths(p).any(|dir| dir.join(program).is_file()))
}

/// How `pkexec dpkg -i` ended, by its exit code: installed, or why not
/// (docs/08, "Install"). `pkexec` ends with 126 when the user closed the
/// password prompt, and with 127 when permission was not given or could not
/// be asked for at all, as when no password agent runs (issue 324).
pub fn deb_ended(code: Option<i32>, version: &str) -> Result<(), String> {
    let why = match code {
        Some(0) => return Ok(()),
        Some(126) => "the password prompt was closed.".to_owned(),
        Some(127) => {
            "your system did not give permission, or could not ask for the administrator password."
                .to_owned()
        }
        Some(code) => format!("dpkg ended with code {code}."),
        None => "dpkg was stopped.".to_owned(),
    };
    Err(deb_by_hand(&why, version))
}

/// A `.deb` that did not install: why, and how to install it by hand.
pub fn deb_by_hand(why: &str, version: &str) -> String {
    format!(
        "{why} To install it yourself, download the .deb from the release page and run: \
         sudo apt install ./Owlbum_{version}_amd64.deb"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    fn settings(auto: bool, seen: bool, last: Option<i64>) -> Settings {
        Settings {
            updates_auto: auto,
            updates_notice_seen: seen,
            updates_last_check: last,
            ..Settings::default()
        }
    }

    #[test]
    fn only_an_appimage_installs_when_owlbum_closes() {
        assert!(installs_on_close(&Package::AppImage(
            "/a/O.AppImage".into()
        )));
        assert!(!installs_on_close(&Package::Deb));
        assert!(!installs_on_close(&Package::Other));
    }

    #[test]
    fn an_appimage_is_replaced_whole_or_not_at_all() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("Owlbum_0.2.16_amd64.AppImage");
        std::fs::write(&app, b"old").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o750)).unwrap();
        }
        assert!(replace_appimage(&app, b"not a program").is_err());
        assert!(replace_appimage(&app, b"").is_err());
        assert_eq!(std::fs::read(&app).unwrap(), b"old");

        replace_appimage(&app, b"\x7fELFnew").unwrap();
        assert_eq!(std::fs::read(&app).unwrap(), b"\x7fELFnew");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&app).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o750, "still a program");
        }
        assert_eq!(
            std::fs::read_dir(tmp.path()).unwrap().count(),
            1,
            "nothing left over"
        );

        let gone = tmp.path().join("gone").join("O.AppImage");
        assert!(replace_appimage(&gone, b"\x7fELFnew").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn an_appimage_behind_a_link_is_replaced_and_the_link_stays() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("real.AppImage");
        let link = tmp.path().join("owlbum");
        std::fs::write(&app, b"old").unwrap();
        std::os::unix::fs::symlink("real.AppImage", &link).unwrap();
        replace_appimage(&link, b"\x7fELFnew").unwrap();
        assert!(link.is_symlink());
        assert_eq!(std::fs::read(&app).unwrap(), b"\x7fELFnew");
    }

    #[test]
    fn the_quiet_check_needs_every_condition() {
        let ok = settings(true, true, None);
        assert!(quiet_allowed(true, false, &ok, NOW));
        assert!(!quiet_allowed(false, false, &ok, NOW), "not set up");
        assert!(!quiet_allowed(true, true, &ok, NOW), "environment");
        assert!(
            !quiet_allowed(true, false, &settings(false, true, None), NOW),
            "turned off"
        );
        assert!(
            !quiet_allowed(true, false, &settings(true, false, None), NOW),
            "notice unanswered"
        );
    }

    #[test]
    fn the_quiet_check_runs_once_a_day_and_after_the_clock_goes_back() {
        let recent = settings(true, true, Some(NOW - DAY_MS + 1));
        assert!(!quiet_allowed(true, false, &recent, NOW));
        let day = settings(true, true, Some(NOW - DAY_MS));
        assert!(quiet_allowed(true, false, &day, NOW));
        let future = settings(true, true, Some(NOW + 1));
        assert!(quiet_allowed(true, false, &future, NOW));
    }

    #[test]
    fn the_feed_can_be_replaced_by_https_or_a_local_address_in_development() {
        assert_eq!(feed(None, false).unwrap(), FEED_URL);
        assert_eq!(feed(Some(""), false).unwrap(), FEED_URL);
        assert_eq!(
            feed(Some("https://x.test/l.json"), false).unwrap(),
            "https://x.test/l.json"
        );
        assert!(feed(Some("http://127.0.0.1:8000/l.json"), false).is_err());
        assert!(feed(Some("http://127.0.0.1:8000/l.json"), true).is_ok());
        assert!(feed(Some("http://example.com/l.json"), true).is_err());
        assert!(feed(Some("http://127.0.0.1.example.com/l.json"), true).is_err());
    }

    #[test]
    fn a_reason_is_the_first_line_at_most_300_characters() {
        assert_eq!(reason("\n  first line  \nsecond"), "first line");
        assert_eq!(reason(&"x".repeat(400)).chars().count(), 300);
        assert_eq!(reason(""), "unknown error");
    }

    #[test]
    fn only_a_newer_version_is_offered() {
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(!is_newer("0.1.2", "0.1.2"));
        assert!(!is_newer("0.1.1", "0.1.2"));
    }

    #[test]
    fn release_notes_name_the_tag() {
        assert_eq!(
            release_notes_url("0.2.0"),
            "https://github.com/funvill/Owlbum/releases/tag/v0.2.0"
        );
    }

    #[test]
    fn the_taskbar_shows_only_a_download() {
        let at = |kind, percent| UpdateState {
            state: kind,
            version: Some("0.2.0".into()),
            percent,
        };
        assert_eq!(
            taskbar_percent(&at(UpdateStateKind::Downloading, Some(42))),
            Some(42)
        );
        assert_eq!(
            taskbar_percent(&at(UpdateStateKind::Downloading, None)),
            Some(0)
        );
        assert_eq!(
            taskbar_percent(&at(UpdateStateKind::Ready, Some(100))),
            None
        );
        assert_eq!(taskbar_percent(&at(UpdateStateKind::Available, None)), None);
    }

    #[test]
    fn only_404_reads_as_nothing_published() {
        assert_eq!(feed_status(404), Ok(()));
        assert_eq!(feed_status(410), Ok(()));
        assert_eq!(feed_status(200), Ok(()));
        assert_eq!(
            feed_status(500),
            Err("The update server answered HTTP 500.".to_owned())
        );
        assert!(feed_status(403).is_err());
        assert!(feed_status(503).is_err());
    }

    #[test]
    fn a_deb_install_that_did_not_happen_says_why_and_how_to_do_it_by_hand() {
        assert_eq!(deb_ended(Some(0), "0.2.20"), Ok(()));

        let closed = deb_ended(Some(126), "0.2.20").unwrap_err();
        assert!(closed.starts_with("the password prompt was closed."));
        // No password agent: nothing was ever asked (issue 324).
        let unasked = deb_ended(Some(127), "0.2.20").unwrap_err();
        assert!(unasked.starts_with("your system did not give permission"));
        let dpkg = deb_ended(Some(2), "0.2.20").unwrap_err();
        assert!(dpkg.starts_with("dpkg ended with code 2."));
        let stopped = deb_ended(None, "0.2.20").unwrap_err();
        assert!(stopped.starts_with("dpkg was stopped."));

        for said in [closed, unasked, dpkg, stopped] {
            assert!(said.ends_with("sudo apt install ./Owlbum_0.2.20_amd64.deb"));
            assert_eq!(reason(&said), said, "shown whole, on one line");
        }
    }

    #[test]
    fn a_failed_install_is_told_to_the_next_start_once() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(take_install_failed(tmp.path()), None);
        record_install_failed(
            tmp.path(),
            "the installer could not start
more",
        );
        assert_eq!(
            take_install_failed(tmp.path()).as_deref(),
            Some("the installer could not start")
        );
        assert_eq!(take_install_failed(tmp.path()), None);
    }

    #[test]
    fn an_appimage_installs_only_where_its_folder_can_be_written() {
        let app = Package::AppImage("/opt/apps/Owlbum.AppImage".into());
        assert_eq!(install_check(&app, |_| true, false), InstallCheck::Go);
        assert_eq!(
            install_check(&app, |f| f != std::path::Path::new("/opt/apps"), true),
            InstallCheck::Cannot("it cannot write to /opt/apps.".into())
        );
    }

    #[test]
    fn a_deb_asks_first_and_needs_pkexec() {
        assert_eq!(
            install_check(&Package::Deb, |_| true, true),
            InstallCheck::AskPassword
        );
        assert_eq!(
            install_check(&Package::Deb, |_| true, false),
            InstallCheck::Cannot(
                "there is no way to ask for the administrator password (pkexec).".into()
            )
        );
        assert_eq!(
            install_check(&Package::Other, |_| false, false),
            InstallCheck::Go
        );
    }

    #[test]
    fn a_folder_is_writable_when_a_file_can_be_made_there() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(folder_writable(tmp.path()));
        assert_eq!(
            std::fs::read_dir(tmp.path()).unwrap().count(),
            0,
            "probe left"
        );
        assert!(!folder_writable(&tmp.path().join("missing")));
    }

    #[test]
    fn a_program_is_found_on_the_path() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("pkexec"), b"").unwrap();
        let path =
            std::env::join_paths([tmp.path().join("none"), tmp.path().to_path_buf()]).unwrap();
        assert!(on_path("pkexec", Some(&path)));
        assert!(!on_path("zenity", Some(&path)));
        assert!(!on_path("pkexec", None));
    }
}
