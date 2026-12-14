//! Sidecar files: a `.xmp` file beside each photo that holds what the
//! album knows about it, kept in step as the info changes (docs/02-data.md,
//! "Info that travels with the files", issue 312).
//!
//! An album setting, off at first. Every write that touches a photo marks
//! it in the album's [`Queue`]; a [`Keeper`] thread writes the files once
//! the changes have been quiet for a moment, one write per photo however
//! many changes came. A sidecar that is already there is merged, never
//! rebuilt ([`crate::xmp::build`]).

use std::collections::BTreeSet;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rusqlite::OptionalExtension as _;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use ts_rs::TS;

use crate::album::Album;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::info::travel::{self, AlbumInfo};
use crate::text;
use crate::xmp::{self, Info, Prop, Wrapper};

/// How long the info must be left alone before the files are written.
pub const QUIET: Duration = Duration::from_secs(3);
/// The photos written between two looks at the queue.
const CHUNK: usize = 100;
/// More photos than this still waiting when the album closes are written
/// when it is next opened instead.
const FLUSH_AT_CLOSE: usize = 500;

const META_ON: &str = "sidecars";
const META_RESUME: &str = "sidecars_resume";

/// What a sidecar file is named: the photo's whole file name and `.xmp`.
pub const EXTENSION: &str = ".xmp";

/// True for a sidecar's file name.
pub fn is_sidecar(name: &str) -> bool {
    photo_of(name).is_some()
}

/// The photo's name (or path) a sidecar's name (or path) belongs to: the
/// name without `.xmp`, when what is left is a file Owlbum shows.
pub fn photo_of(sidecar: &str) -> Option<&str> {
    let cut = sidecar.len().checked_sub(EXTENSION.len())?;
    let (photo, ext) = (sidecar.get(..cut)?, sidecar.get(cut..)?);
    let name = photo.rsplit('/').next().unwrap_or(photo);
    (ext.eq_ignore_ascii_case(EXTENSION) && crate::media::is_supported(name)).then_some(photo)
}

/// The sidecar beside the photo at `photo`.
pub fn path_of(photo: &Path) -> PathBuf {
    let mut name = photo.as_os_str().to_owned();
    name.push(EXTENSION);
    PathBuf::from(name)
}

/// The sha1 of `bytes`, hex.
pub fn hash_of(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .fold(String::with_capacity(40), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Parser generation, size and mtime of `path`; None when it is not there.
pub fn stamp_of(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    Some(stamp(meta.len(), crate::scan::walk::mtime_ms(&meta)))
}

/// Parser generation, size and mtime.
pub fn stamp(size: u64, mtime_ms: i64) -> String {
    format!("{}{size}:{mtime_ms}", xmp::READ_STAMP)
}

#[derive(Default)]
struct Pending {
    ids: BTreeSet<i64>,
    /// When a photo was last marked.
    last: Option<Instant>,
    stop: bool,
    /// Photos taken by the writer whose files are not written yet: still
    /// waiting, as far as anyone asking can tell.
    writing: usize,
}

/// The photos whose sidecars wait to be written.
#[derive(Default)]
pub struct Queue {
    on: AtomicBool,
    pending: Mutex<Pending>,
    wake: Condvar,
}

impl std::fmt::Debug for Queue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Queue")
            .field("on", &self.is_on())
            .field("waiting", &self.waiting())
            .finish()
    }
}

impl Queue {
    /// A queue for an album whose setting is `on`.
    pub fn new(on: bool) -> Self {
        Self {
            on: AtomicBool::new(on),
            ..Self::default()
        }
    }

    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// True while the album keeps sidecars.
    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }

    /// Photos waiting for their file, those being written included.
    pub fn waiting(&self) -> usize {
        let p = self.pending();
        p.ids.len() + p.writing
    }

    /// The info of `ids` changed. Nothing is kept while the setting is off.
    pub fn mark(&self, ids: impl IntoIterator<Item = i64>) {
        if !self.is_on() {
            return;
        }
        let mut p = self.pending();
        let before = p.ids.len();
        p.ids.extend(ids);
        if p.ids.len() > before {
            p.last = Some(Instant::now());
            drop(p);
            self.wake.notify_all();
        }
    }

    fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::SeqCst);
        if !on {
            self.pending().ids.clear();
        }
    }

    fn stop(&self) {
        self.pending().stop = true;
        self.wake.notify_all();
    }

    /// Waits until photos have been quiet for `quiet`, and answers up to
    /// [`CHUNK`] of them. None once the keeper is stopped and nothing more
    /// is to be written.
    fn next(&self, quiet: Duration) -> Option<Vec<i64>> {
        let mut p = self.pending();
        // Asking for more means the last chunk is written.
        p.writing = 0;
        loop {
            if p.stop && (p.ids.is_empty() || p.ids.len() > FLUSH_AT_CLOSE) {
                return None;
            }
            let ready = p.stop || p.last.is_none_or(|t| t.elapsed() >= quiet);
            if !p.ids.is_empty() && ready {
                let take: Vec<i64> = p.ids.iter().copied().take(CHUNK).collect();
                for id in &take {
                    p.ids.remove(id);
                }
                p.writing = take.len();
                return Some(take);
            }
            p = if p.ids.is_empty() {
                self.wake.wait(p).unwrap_or_else(|e| e.into_inner())
            } else {
                let left = quiet.saturating_sub(p.last.map_or(quiet, |t| t.elapsed()));
                self.wake
                    .wait_timeout(p, left.max(Duration::from_millis(5)))
                    .unwrap_or_else(|e| e.into_inner())
                    .0
            };
        }
    }
}

/// Reads the album's setting from its database.
pub fn setting(conn: &rusqlite::Connection) -> bool {
    crate::album::schema::meta(conn, META_ON).is_ok_and(|v| v.as_deref() == Some("1"))
}

/// `album_sidecars`'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SidecarStatus {
    /// The album keeps a `.xmp` file beside each photo.
    pub enabled: bool,
    /// Photos whose file is still to be written.
    pub waiting: u32,
}

/// `album_sidecars()`.
pub fn status(album: &Album) -> SidecarStatus {
    let q = album.sidecars();
    SidecarStatus {
        enabled: q.is_on(),
        waiting: u32::try_from(q.waiting()).unwrap_or(u32::MAX),
    }
}

/// Queues every photo's file: what all of them are written as changed
/// (the album's list of fields). Nothing when the setting is off.
pub fn mark_all(album: &Album) {
    if album.sidecars().is_on()
        && let Ok(ids) = every_photo(album)
    {
        album.sidecars().mark(ids);
    }
}

fn every_photo(album: &Album) -> AppResult<Vec<i64>> {
    album.db().read(|conn| {
        let mut st = conn
            .prepare("SELECT id FROM photos WHERE missing = 0 AND scan_error IS NULL")
            .map_err(crate::album::sqlite_error(text::album::READING_DATABASE))?;
        let ids = st
            .query_map([], |r| r.get(0))
            .and_then(Iterator::collect::<rusqlite::Result<Vec<i64>>>)
            .map_err(crate::album::sqlite_error(text::album::READING_DATABASE))?;
        Ok(ids)
    })
}

fn set_meta(album: &Album, key: &'static str, value: Option<&'static str>) -> AppResult<()> {
    album.db().write(move |tx| {
        match value {
            Some(v) => tx.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
                [key, v],
            ),
            None => tx.execute("DELETE FROM meta WHERE key = ?1", [key]),
        }
        .map_err(crate::album::sqlite_error(text::album::WRITING_DATABASE))?;
        Ok(())
    })
}

/// `album_sidecars_set(enabled)`: turns the album's sidecars on or off.
/// Turning them on writes a file for every photo that has info; turning
/// them off leaves the files where they are. Errors: `view_only`.
pub fn set_enabled(album: &Album, enabled: bool) -> AppResult<SidecarStatus> {
    if album.is_view_only() {
        return Err(AppError::new(ErrorCode::ViewOnly, text::photo::VIEW_ONLY));
    }
    set_meta(album, META_ON, enabled.then_some("1"))?;
    album.sidecars().set_on(enabled);
    if enabled {
        album.sidecars().mark(every_photo(album)?);
    } else {
        set_meta(album, META_RESUME, None)?;
    }
    Ok(status(album))
}

/// Writes the sidecars of an open album in the background. Dropping it
/// writes what still waits (unless that is a great many photos, which are
/// then written at the next open) and ends the thread; drop it before the
/// album.
pub struct Keeper {
    queue: Arc<Queue>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Keeper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keeper").finish_non_exhaustive()
    }
}

impl Keeper {
    /// Starts keeping `album`'s sidecars, writing after `quiet` without a
    /// change ([`QUIET`]). A view-only album gets no thread.
    pub fn start(album: Arc<Album>, quiet: Duration) -> Self {
        let queue = Arc::clone(album.sidecars());
        if album.is_view_only() {
            return Self {
                queue,
                thread: None,
            };
        }
        let thread = std::thread::Builder::new()
            .name("owlbum-sidecars".into())
            .spawn(move || keep(&album, quiet))
            .ok();
        Self { queue, thread }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.queue.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn keep(album: &Album, quiet: Duration) {
    let queue = Arc::clone(album.sidecars());
    // Photos left unwritten when the album was last closed.
    let resume = album
        .db()
        .read(|conn| crate::album::schema::meta(conn, META_RESUME))
        .is_ok_and(|v| v.is_some());
    if resume && queue.is_on() {
        if let Ok(ids) = every_photo(album) {
            queue.mark(ids);
        }
        let _ = set_meta(album, META_RESUME, None);
    }
    while let Some(ids) = queue.next(quiet) {
        for id in ids {
            if !queue.is_on() {
                break;
            }
            sync(album, id);
        }
    }
    if queue.is_on() && queue.waiting() > 0 {
        let _ = set_meta(album, META_RESUME, Some("1"));
    }
}

struct Plan {
    path: PathBuf,
    info: Info,
    owned: Vec<Prop>,
    /// A field that is on is written as keywords, so the album holds the
    /// typed keywords of a file.
    keywords_field: bool,
    stamp: Option<String>,
    hash: Option<String>,
}

fn plan(album: &Album, id: i64) -> Option<Plan> {
    let root = album.location().root.clone();
    album
        .db()
        .read(move |conn| {
            let row = conn
                .query_row(
                    "SELECT rel_path, sidecar_stamp, sidecar_hash FROM photos
                      WHERE id = ?1 AND missing = 0",
                    [id],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, Option<String>>(1)?,
                            r.get::<_, Option<String>>(2)?,
                        ))
                    },
                )
                .optional()
                .ok()
                .flatten();
            Ok(row.map(|(rel, stamp, hash)| Plan {
                path: path_of(&root.join(rel)),
                info: travel::gather(conn, id, AlbumInfo::ALL),
                owned: travel::owned(conn),
                keywords_field: travel::fields_of(conn)
                    .iter()
                    .any(|f| f.enabled && travel::prop_of(&f.property) == Some(Prop::Subject)),
                stamp,
                hash,
            }))
        })
        .ok()
        .flatten()
}

fn record(album: &Album, id: i64, stamp: Option<String>, hash: Option<String>) {
    let _ = album.db().write(move |tx| {
        tx.execute(
            "UPDATE photos SET sidecar_stamp = ?2, sidecar_hash = ?3 WHERE id = ?1",
            rusqlite::params![id, stamp, hash],
        )
        .map_err(crate::album::sqlite_error(text::album::WRITING_DATABASE))?;
        Ok(())
    });
}

/// Writes `bytes` to `path` through a file beside it and a rename, so a
/// crash leaves the old file whole.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".owlbum-tmp");
    let tmp = PathBuf::from(tmp);
    let written = fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    if let Err(e) = written.and_then(|()| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Leaves in a file that is already there what another program wrote and
/// the album does not hold, which replacing Owlbum's properties whole
/// would lose:
///
/// - a rating below the star's (the album has a star, not a rating): the
///   rating is Owlbum's only where it and the star disagree about the star;
/// - alternative text, when no model has described the photo;
/// - keywords, when no field of the album is written as keywords: the
///   file's are kept beside the models'.
fn keep_theirs(plan: &mut Plan, theirs: &Info) {
    let rated = |info: &Info| {
        info.text(Prop::Rating)
            .and_then(|r| r.trim().parse::<f64>().ok())
            .is_some_and(|r| r >= 4.0)
    };
    if rated(theirs) == rated(&plan.info) {
        plan.owned.retain(|p| *p != Prop::Rating);
    }
    if plan.info.list(Prop::AltText).is_empty() {
        plan.owned.retain(|p| *p != Prop::AltText);
    }
    if !plan.keywords_field {
        for word in theirs.list(Prop::Subject) {
            if !plan.info.list(Prop::Subject).contains(word) {
                plan.info.add(Prop::Subject, word);
            }
        }
    }
}

/// Brings photo `id`'s sidecar in step with the album: written when the
/// photo has info, merged into a file that is there, removed when Owlbum's
/// values were all it held. A file Owlbum cannot read as XMP is left as it
/// is. Answers true when a file was written or removed.
pub fn sync(album: &Album, id: i64) -> bool {
    let Some(mut plan) = plan(album, id) else {
        return false;
    };
    let existing = match fs::read(&plan.path) {
        Ok(b) if b.len() <= xmp::MAX_PACKET => Some(b),
        Ok(_) => return false,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return false,
    };
    if let Some(theirs) = existing.as_deref().map(xmp::read) {
        keep_theirs(&mut plan, &theirs);
    }
    let Ok(target) = xmp::build(
        existing.as_deref(),
        &plan.owned,
        &plan.info,
        Wrapper::Sidecar,
    ) else {
        return false;
    };
    let seen = |bytes: &[u8]| {
        // What an older parser left unread in the file is still unread: its
        // generation stays until the scan reads it (issue 330).
        let old = plan
            .stamp
            .as_deref()
            .filter(|s| !s.starts_with(xmp::READ_STAMP))
            .map(|s| {
                if s.starts_with(xmp::NAMES_STAMP) {
                    xmp::NAMES_STAMP
                } else {
                    ""
                }
            });
        let stamp = stamp_of(&plan.path).map(|now| match old {
            Some(old) => now.replacen(xmp::READ_STAMP, old, 1),
            None => now,
        });
        let hash = Some(hash_of(bytes));
        if stamp != plan.stamp || hash != plan.hash {
            record(album, id, stamp, hash);
        }
    };
    match (existing, target) {
        (None, None) => {
            if plan.hash.is_some() {
                record(album, id, None, None);
            }
            false
        }
        (Some(old), Some(new)) if old == new => {
            seen(&new);
            false
        }
        (Some(_), Some(new)) if plan.info.is_empty() && xmp::is_bare(&new) => {
            let gone = fs::remove_file(&plan.path).is_ok();
            if gone {
                record(album, id, None, None);
            }
            gone
        }
        (_, Some(new)) => {
            // The folder is gone with the photo, or cannot be written:
            // tried again at the next change.
            let wrote = write_whole(&plan.path, &new).is_ok();
            if wrote {
                seen(&new);
            }
            wrote
        }
        (Some(_), None) => false,
    }
}

#[cfg(test)]
pub(crate) mod tests;
