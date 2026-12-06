//! File actions: trash, reveal, copy, drag (`file_`), docs/06-editing-and-
//! file-actions.md, "File actions" and "Dragging photos out".
//!
//! Every command takes photo ids; Rust resolves them to paths, shows the
//! confirm, writes the clipboard and starts the drag, so the page never
//! names a path. The platform calls sit behind [`Desktop`], which `run`
//! fills with the real ones (`crate::desktop`) and shell tests with fakes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::commands::off_main;
use crate::session::Session;
use crate::{area, command};
use owlbum_core::album::{AlbumChanged, ChangeReason};
use owlbum_core::files::copies::{
    self, Checked, CopiesCheck, CopiesProgress, CopyOptions, CopySource, SavedCopies,
};
use owlbum_core::files::presets::{self, CopyPreset};
use owlbum_core::files::{
    self, Capabilities, CopiedFiles, CopiedImage, CopiedPaths, CopyAs, DragCache, Dragged,
    SavedFrame, Target, TrashQuestion, Trashed,
};
use owlbum_core::media::MediaKind;
use owlbum_core::scan::Scanner;
use owlbum_core::thumbs::{Kind, Thumbs};
use owlbum_core::{AppError, ErrorCode, text};
use tauri::{AppHandle, Manager, Runtime};

area! {
    prefix: "file",
    commands: [
        file_copies_cancel,
        file_copies_pick_folder,
        file_copy_preset_read,
        file_copy_preset_write,
        file_copy_presets,
        file_copies_check,
        file_copies_reveal,
        file_copy_files,
        file_copy_image,
        file_copy_paths,
        file_copy_text,
        file_prepare_drag,
        file_reveal,
        file_save_copies,
        file_save_frame,
        file_start_drag,
        file_trash,
        file_trash_ask,
    ],
    events: [CopiesProgress],
}

/// The platform calls of file actions. Each answers a reason for the user
/// when it fails.
pub trait Desktop: Send + Sync {
    /// Moves one file to the Recycle Bin or Trash; never deletes it.
    fn trash(&self, path: &Path) -> Result<(), String>;
    /// Opens the file manager with the file selected.
    fn reveal(&self, path: &Path) -> Result<(), String>;
    /// Puts text on the clipboard.
    fn copy_text(&self, text: &str) -> Result<(), String>;
    /// Puts a picture (8-bit RGBA) on the clipboard.
    fn copy_image(&self, width: u32, height: u32, rgba: Vec<u8>) -> Result<(), String>;
    /// Puts a list of files on the clipboard. Only called where
    /// [`Capabilities::current`] says `files`.
    fn copy_files(&self, paths: &[PathBuf]) -> Result<(), String>;
    /// Starts dragging `paths` out with `icon` (PNG bytes), offering copy
    /// only, never move. Only called where the platform offers drag-out.
    fn start_drag(&self, paths: Vec<PathBuf>, icon: Vec<u8>) -> Result<(), String>;
    /// A native folder picker titled `title`, starting in `start` when it
    /// is a folder. None when cancelled.
    fn pick_folder(&self, _title: &str, _start: Option<&Path>) -> Option<PathBuf> {
        None
    }
    /// A native dialog to choose where a file named `name` is written,
    /// showing files that end in `extension`. None when cancelled.
    fn save_file(
        &self,
        _title: &str,
        _name: &str,
        _kind: &str,
        _extension: &str,
    ) -> Option<PathBuf> {
        None
    }
    /// A native dialog to choose a file that ends in `extension` to read.
    /// None when cancelled.
    fn open_file(&self, _title: &str, _kind: &str, _extension: &str) -> Option<PathBuf> {
        None
    }
    /// The close question in `file` mode (docs/06, "Closing and
    /// quitting"). True for "Close anyway".
    fn confirm_close(&self, _message: &str, _detail: &str) -> bool {
        true
    }
}

/// The app's [`Desktop`], managed as state.
#[derive(Clone)]
pub struct DesktopShell(pub Arc<dyn Desktop>);

/// A drag prepared on pointer-down: the files and the icon.
#[derive(Clone)]
pub struct PreparedDrag {
    paths: Vec<PathBuf>,
    with_edits: bool,
    icon: Vec<u8>,
}

/// The latest trash question: its ticket and the photos it named. Asking
/// again replaces it; `file_trash` uses it once. Managed as state by
/// `setup`.
#[derive(Default)]
pub struct TrashAsked(Mutex<(u64, Option<Vec<i64>>)>);

impl TrashAsked {
    fn ask(&self, ids: Vec<i64>) -> u64 {
        let mut held = self.0.lock().unwrap_or_else(|p| p.into_inner());
        held.0 += 1;
        held.1 = Some(ids);
        held.0
    }

    fn take(&self, ticket: u64) -> Option<Vec<i64>> {
        let mut held = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if held.0 == ticket {
            held.1.take()
        } else {
            None
        }
    }
}

/// The Save copies job (docs/06, "Save copies"): whether one runs, its
/// Cancel, and the first copy of the last job for Show in folder.
/// Managed as state by `setup`.
#[derive(Default)]
pub struct CopiesJob {
    running: AtomicBool,
    stop: Arc<AtomicBool>,
    first: Mutex<Option<PathBuf>>,
}

/// The one prepared drag, managed as state by `setup`.
#[derive(Default)]
pub struct DragPrep(pub DragCache<PreparedDrag>);

pub(crate) fn desktop<R: Runtime>(app: &AppHandle<R>) -> Result<Arc<dyn Desktop>, AppError> {
    app.try_state::<DesktopShell>()
        .map(|d| Arc::clone(&d.0))
        .ok_or_else(|| AppError::internal(text::files::COPYING))
}

fn scanner<R: Runtime>(app: &AppHandle<R>) -> Result<Arc<Scanner>, AppError> {
    Ok(app.state::<Session>().queries()?.0)
}

fn exists(p: &Path) -> bool {
    p.exists()
}

fn resolve(scanner: &Scanner, ids: &[i64], limit: usize) -> Result<files::Targets, AppError> {
    let open = scanner.open();
    files::resolve(open.album, open.overlay, ids, limit, &exists)
}

command! {
    /// The question before moving the photos `photo_ids` to the Recycle
    /// Bin or Trash (docs/06, "Move to the Recycle Bin or Trash"). Only
    /// photos whose files exist are asked about; none left answers None
    /// and the page shows nothing. The page shows the question in its own
    /// dialog, where Cancel is the default button, and passes the ticket
    /// to `file_trash` on yes. Errors: `view_only`, `photo_not_found`,
    /// `no_album`.
    pub async fn file_trash_ask<R: Runtime>(photo_ids: Vec<i64>; app: AppHandle<R>) -> Option<TrashQuestion> {
        let scanner = scanner(&app)?;
        off_main(text::files::TRASHING, move || {
            files::check_writable(scanner.album())?;
            let targets = resolve(&scanner, &photo_ids, usize::MAX)?;
            let Some(first) = targets.photos.first() else {
                return Ok(None);
            };
            let count = targets.photos.len();
            let ids = targets.photos.iter().map(|t| t.photo.id).collect();
            let ticket = app.state::<TrashAsked>().ask(ids);
            Ok(Some(TrashQuestion {
                ticket,
                count,
                message: text::files::trash_message(count, &first.name),
                detail: text::files::trash_detail(count),
                button: text::files::trash_button(),
            }))
        })
        .await
    }
}

command! {
    /// Moves the photos of the trash question `ticket` to the Recycle Bin
    /// or Trash, after the user agreed (docs/06, "Move to the Recycle Bin
    /// or Trash"). A ticket that is not the latest question's, or was
    /// used, answers `cancelled` and changes nothing. Photos whose files
    /// went since the question are left out. Moved photos' rows are
    /// marked missing and `album_changed` is sent with reason `trashed`.
    /// Errors: `view_only`, `no_album`, `trash_failed`.
    pub async fn file_trash<R: Runtime>(ticket: u64; app: AppHandle<R>) -> Trashed {
        let scanner = scanner(&app)?;
        let desktop = desktop(&app)?;
        let asked = app.state::<TrashAsked>().take(ticket);
        let out = off_main(text::files::TRASHING, move || {
            files::check_writable(scanner.album())?;
            let album = scanner.album();
            let Some(photo_ids) = asked else {
                return Ok(Trashed { cancelled: true, revision: album.revision(), ..Trashed::default() });
            };
            let targets = match resolve(&scanner, &photo_ids, usize::MAX) {
                Ok(t) => t.photos,
                Err(e) if e.code == ErrorCode::PhotoNotFound => Vec::new(),
                Err(e) => return Err(e),
            };
            let bin = |p: &Path| match files::no_bin_reason(p) {
                Some(reason) => Err(reason),
                None => desktop.trash(p),
            };
            files::trash(album, &targets, &bin)
        })
        .await
        .map_err(|e| match e.code {
            ErrorCode::Internal => AppError::new(ErrorCode::TrashFailed, text::files::trash_failed(&e.message)),
            _ => e,
        })?;
        if !out.trashed.is_empty() {
            let _ = crate::events::emit(
                &app,
                &AlbumChanged {
                    revision: out.revision,
                    reason: ChangeReason::Trashed,
                    rekeyed: Vec::new(),
                },
            );
        }
        Ok(out)
    }
}

command! {
    /// Opens the file manager with the photo's file selected (docs/06,
    /// "Show in folder"). Errors: `photo_not_found`, `file_missing`,
    /// `internal`.
    pub async fn file_reveal<R: Runtime>(photo_id: i64; app: AppHandle<R>) -> () {
        let scanner = scanner(&app)?;
        let desktop = desktop(&app)?;
        off_main(text::files::REVEALING, move || {
            let open = scanner.open();
            let target = files::resolve_one(open.album, open.overlay, photo_id, &exists)?;
            desktop
                .reveal(&target.photo.path)
                .map_err(|r| AppError::new(ErrorCode::Internal, text::files::reveal_failed(&r)))
        })
        .await
    }
}

command! {
    /// Puts the absolute paths of the photos on the clipboard as text, one
    /// per line, in the order sent, at most 500 (docs/06, "Copy path").
    /// Errors: `photo_not_found`, `clipboard_failed`.
    pub async fn file_copy_paths<R: Runtime>(photo_ids: Vec<i64>; app: AppHandle<R>) -> CopiedPaths {
        let scanner = scanner(&app)?;
        let desktop = desktop(&app)?;
        off_main(text::files::COPYING, move || {
            let open = scanner.open();
            // A path is copied whether or not its file is there.
            let targets = files::resolve(open.album, open.overlay, &photo_ids, files::LIMIT, &|_| true)?;
            desktop
                .copy_text(&files::path_lines(&targets.photos))
                .map_err(|r| AppError::new(ErrorCode::ClipboardFailed, text::files::copy_path_failed(&r)))?;
            Ok(CopiedPaths { copied: targets.photos.len(), dropped: targets.dropped })
        })
        .await
    }
}

/// The most text `file_copy_text` takes, in bytes.
const MAX_COPY_TEXT: usize = 1 << 20;

command! {
    /// Puts `content` on the clipboard as plain text: the details panel's
    /// Copy button (docs/04-browsing.md, "The details panel"). At most
    /// 1 MiB. Errors: `internal` for more, `clipboard_failed`.
    pub async fn file_copy_text<R: Runtime>(content: String; app: AppHandle<R>) -> () {
        if content.len() > MAX_COPY_TEXT {
            return Err(AppError::internal(text::files::COPYING_TEXT));
        }
        let desktop = desktop(&app)?;
        off_main(text::files::COPYING_TEXT, move || {
            desktop
                .copy_text(&content)
                .map_err(|r| AppError::new(ErrorCode::ClipboardFailed, text::files::copy_text_failed(&r)))
        })
        .await
    }
}

command! {
    /// Puts the picture of one photo on the clipboard, upright, at most 50
    /// megapixels (docs/06, "Copy image (one photo)"). A video's file is
    /// copied instead. The photo's stored edit is drawn through the edit
    /// renderer. Errors: `photo_not_found`, `file_missing`,
    /// `internal` (cannot be read), `clipboard_failed`.
    pub async fn file_copy_image<R: Runtime>(photo_id: i64; app: AppHandle<R>) -> CopiedImage {
        let scanner = scanner(&app)?;
        let desktop = desktop(&app)?;
        off_main(text::files::COPYING, move || {
            let open = scanner.open();
            let target = files::resolve_one(open.album, open.overlay, photo_id, &exists)?;
            let failed = |r: String| AppError::new(ErrorCode::ClipboardFailed, text::files::copy_image_failed(&r));
            if target.photo.kind == MediaKind::Video {
                copy_files_to(&*desktop, std::slice::from_ref(&target)).map_err(failed)?;
                return Ok(CopiedImage { scaled: false, file: true });
            }
            let edit = files::stored_edit(open.album, photo_id);
            let picture = files::picture(&target, edit.as_ref())?;
            desktop
                .copy_image(picture.width, picture.height, picture.rgba)
                .map_err(failed)?;
            Ok(CopiedImage { scaled: picture.scaled, file: false })
        })
        .await
    }
}

command! {
    /// Saves the frame of a video showing at `at_ms` as a new JPEG next to
    /// it, named after the video and the time, never over a file that is
    /// there (docs/06, "Save frame as photo"). The watch or the next scan
    /// adds it to the album. Errors: `photo_not_found`, `file_missing`,
    /// `view_only`, `not_supported` (not a video, or the system cannot
    /// read it), `internal` (cannot be written).
    pub async fn file_save_frame<R: Runtime>(photo_id: i64, at_ms: u64; app: AppHandle<R>) -> SavedFrame {
        let scanner = scanner(&app)?;
        off_main(text::files::SAVING_FRAME, move || {
            let open = scanner.open();
            files::check_writable(open.album)?;
            let target = files::resolve_one(open.album, open.overlay, photo_id, &exists)?;
            files::save_frame(&target, at_ms)
        })
        .await
    }
}

/// Puts the files of `targets` on the clipboard where the platform can,
/// else their paths as text. Answers which.
fn copy_files_to(desktop: &dyn Desktop, targets: &[Target]) -> Result<CopyAs, String> {
    match Capabilities::current().copy_files {
        CopyAs::Files => {
            let paths: Vec<PathBuf> = targets.iter().map(|t| t.photo.path.clone()).collect();
            desktop.copy_files(&paths).map(|()| CopyAs::Files)
        }
        CopyAs::Paths => desktop
            .copy_text(&files::path_lines(targets))
            .map(|()| CopyAs::Paths),
    }
}

command! {
    /// Puts the original files of the photos on the clipboard, at most 500
    /// whose files exist, in the order sent (docs/06, "Copy several
    /// photos"). Where the platform cannot, their paths go as text and
    /// `as` is `paths`. Errors: `photo_not_found`, `clipboard_failed`.
    pub async fn file_copy_files<R: Runtime>(photo_ids: Vec<i64>; app: AppHandle<R>) -> CopiedFiles {
        let scanner = scanner(&app)?;
        let desktop = desktop(&app)?;
        off_main(text::files::COPYING, move || {
            let targets = resolve(&scanner, &photo_ids, files::LIMIT)?;
            if targets.photos.is_empty() {
                return Err(AppError::new(ErrorCode::PhotoNotFound, text::files::NOT_FOUND_MANY));
            }
            let copied_as = copy_files_to(&*desktop, &targets.photos)
                .map_err(|r| AppError::new(ErrorCode::ClipboardFailed, text::files::copy_files_failed(&r)))?;
            Ok(CopiedFiles {
                copied: targets.photos.len(),
                dropped: targets.dropped,
                copied_as,
                with_edits: targets.with_edits(),
            })
        })
        .await
    }
}

/// Resolves the photos of a drag and makes its icon from the first one's
/// small thumbnail.
fn prepare<R: Runtime>(
    app: &AppHandle<R>,
    scanner: &Scanner,
    ids: &[i64],
) -> Result<PreparedDrag, AppError> {
    let targets = resolve(scanner, ids, files::LIMIT)?;
    let small = match (targets.photos.first(), app.try_state::<Thumbs>()) {
        (Some(first), Some(thumbs)) => thumbs.thumbnail(&first.photo, Kind::Small),
        _ => None,
    };
    Ok(PreparedDrag {
        paths: targets
            .photos
            .iter()
            .map(|t| t.photo.path.clone())
            .collect(),
        with_edits: targets.with_edits(),
        icon: files::drag_icon(small.as_deref()),
    })
}

command! {
    /// Called on pointer-down on a tile or the preview: resolves the
    /// photos and loads the drag icon, kept for exactly these ids for 10
    /// seconds (docs/06, "Starting the drag"). Never fails; a failure shows
    /// when the drag starts.
    pub async fn file_prepare_drag<R: Runtime>(photo_ids: Vec<i64>; app: AppHandle<R>) -> () {
        if !Capabilities::current().drag_out {
            return Ok(());
        }
        let Ok(scanner) = scanner(&app) else {
            return Ok(());
        };
        let _ = off_main(text::files::DRAGGING, move || {
            if let Ok(prepared) = prepare(&app, &scanner, &photo_ids)
                && let Some(prep) = app.try_state::<DragPrep>()
            {
                prep.0.put(photo_ids, Instant::now(), prepared);
            }
            Ok(())
        })
        .await;
        Ok(())
    }
}

command! {
    /// Starts dragging the photos' original files out of the window, using
    /// the preparation for the same ids when it is fresh (docs/06,
    /// "Dragging photos out"). Errors: `not_supported` where the platform
    /// does not offer it, `photo_not_found`, `file_missing` when no file is
    /// left, `drag_failed`.
    pub async fn file_start_drag<R: Runtime>(photo_ids: Vec<i64>; app: AppHandle<R>) -> Dragged {
        if !Capabilities::current().drag_out {
            return Err(AppError::new(ErrorCode::NotSupported, text::files::NOT_SUPPORTED));
        }
        let scanner = scanner(&app)?;
        let desktop = desktop(&app)?;
        off_main(text::files::DRAGGING, move || {
            let held = app
                .try_state::<DragPrep>()
                .and_then(|p| p.0.take(&photo_ids, Instant::now()));
            let mut prepared = match held {
                Some(p) => p,
                None => prepare(&app, &scanner, &photo_ids)?,
            };
            // Checked once more just before the drag starts.
            prepared.paths.retain(|p| p.exists());
            if prepared.paths.is_empty() {
                return Err(AppError::new(ErrorCode::FileMissing, text::files::DRAG_GONE));
            }
            let dragged = prepared.paths.len();
            desktop
                .start_drag(prepared.paths, prepared.icon)
                .map_err(|r| AppError::new(ErrorCode::DragFailed, text::files::drag_failed(&r)))?;
            Ok(Dragged { dragged, with_edits: prepared.with_edits })
        })
        .await
    }
}

fn copies_job<R: Runtime>(app: &AppHandle<R>) -> Result<tauri::State<'_, CopiesJob>, AppError> {
    app.try_state::<CopiesJob>()
        .ok_or_else(|| AppError::internal(text::files::SAVING_COPIES))
}

/// Clears the running flag when the job ends, however it ends.
struct Running<'a>(&'a AtomicBool);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

command! {
    /// Saves copies of the photos `photo_ids` into `options.folder` by the
    /// Save as… dialog's choices (docs/06, "Save copies"), one after
    /// another; `file_copies_progress` is sent as each starts and at the
    /// end. Nothing in the album changes and no file is replaced. Photos
    /// whose files are gone are left out. Errors: `photo_not_found`,
    /// `not_a_folder`, `setting_out_of_range`, `internal` when copies are
    /// already being saved.
    pub async fn file_save_copies<R: Runtime>(photo_ids: Vec<i64>, options: CopyOptions; app: AppHandle<R>) -> SavedCopies {
        let scanner = scanner(&app)?;
        let job = copies_job(&app)?;
        if job.running.swap(true, Ordering::SeqCst) {
            return Err(AppError::internal(text::files::COPIES_BUSY));
        }
        let guard = Running(&job.running);
        job.stop.store(false, Ordering::SeqCst);
        let stop = Arc::clone(&job.stop);
        let emit_to = app.clone();
        let album_info = options.album_info();
        let out = off_main(text::files::SAVING_COPIES, move || {
            let open = scanner.open();
            let targets = files::resolve(open.album, open.overlay, &photo_ids, usize::MAX, &exists)?;
            let items: Vec<CopySource> = targets
                .photos
                .iter()
                .map(|t| {
                    CopySource::of(
                        t,
                        files::stored_edit(open.album, t.photo.id),
                        owlbum_core::info::exif_edit::overrides_of(open.album, t.photo.id),
                        owlbum_core::info::travel::copy_info_of(open.album, t.photo.id, album_info),
                        owlbum_core::info::travel::place_of(open.album, t.photo.id, album_info),
                    )
                    .titled(owlbum_core::info::travel::title_of(open.album, t.photo.id))
                })
                .collect();
            copies::save_copies(&items, &options, &stop, &|p| {
                let _ = crate::events::emit(&emit_to, &p);
            })
        })
        .await;
        drop(guard);
        let out = out?;
        if out.first.is_some() {
            *job.first.lock().unwrap_or_else(|p| p.into_inner()) = out.first.clone();
        }
        Ok(out)
    }
}

command! {
    /// Stops the running Save copies job after the photo being copied.
    /// Nothing happens, and no error, when none runs.
    pub async fn file_copies_cancel<R: Runtime>(; app: AppHandle<R>) -> () {
        if let Some(job) = app.try_state::<CopiesJob>() {
            job.stop.store(true, Ordering::SeqCst);
        }
        Ok(())
    }
}

command! {
    /// The native folder picker of the Save as… dialog, starting in
    /// `start` when it is a folder. Answers the chosen folder, or null when
    /// it was cancelled.
    pub async fn file_copies_pick_folder<R: Runtime>(start: Option<String>; app: AppHandle<R>) -> Option<String> {
        let desktop = desktop(&app)?;
        off_main(text::files::SAVING_COPIES, move || {
            let start = start.map(PathBuf::from);
            Ok(desktop
                .pick_folder(text::files::COPIES_PICK_TITLE, start.as_deref())
                .map(|p| p.display().to_string()))
        })
        .await
    }
}

command! {
    /// What the owner may want to fix before the photos `photo_ids` are
    /// saved by `options` (docs/06, "The check before saving", issue
    /// 315): photos with none of the keywords asked for, with no date, or
    /// smaller than the size, and `.part` files left in the folder.
    /// Empty lists when `options` asks for no check. Nothing is written.
    /// Errors: `photo_not_found`, `setting_out_of_range`.
    pub async fn file_copies_check<R: Runtime>(photo_ids: Vec<i64>, options: CopyOptions; app: AppHandle<R>) -> CopiesCheck {
        if !options.in_range() {
            return Err(AppError::new(ErrorCode::SettingOutOfRange, text::files::COPIES_BAD_OPTIONS));
        }
        if !options.checks() {
            return Ok(CopiesCheck::default());
        }
        let scanner = scanner(&app)?;
        let album_info = options.album_info();
        off_main(text::files::SAVING_COPIES, move || {
            let open = scanner.open();
            let targets = files::resolve(open.album, open.overlay, &photo_ids, usize::MAX, &exists)?;
            let photos: Vec<Checked> = targets
                .photos
                .iter()
                .map(|t| {
                    let info = owlbum_core::info::travel::copy_info_of(open.album, t.photo.id, album_info);
                    let (dated, width, height) = owlbum_core::info::travel::check_facts(open.album, t.photo.id);
                    Checked {
                        name: t.name.clone(),
                        skipped: t.photo.kind == MediaKind::Video || t.photo.duration_ms.is_some(),
                        keywords: info.list(owlbum_core::xmp::Prop::Subject).to_vec(),
                        dated,
                        width,
                        height,
                    }
                })
                .collect();
            Ok(copies::check(&photos, &options))
        })
        .await
    }
}

command! {
    /// The export presets Owlbum ships, in the order the Save as… dialog
    /// lists them (issue 313). The owner's own are the
    /// `save_copies.presets` setting.
    pub fn file_copy_presets() -> Vec<CopyPreset> {
        Ok(presets::built_in())
    }
}

command! {
    /// Writes `preset` to a file the owner chooses in a native dialog, so
    /// it can be shared. Answers the file's path, or null when the dialog
    /// was cancelled. The folder is never part of the file. Errors:
    /// `setting_out_of_range` for a preset that cannot be used, `internal`
    /// when the file cannot be written.
    pub async fn file_copy_preset_write<R: Runtime>(preset: CopyPreset; app: AppHandle<R>) -> Option<String> {
        let desktop = desktop(&app)?;
        off_main(text::files::SAVING_COPIES, move || {
            let preset = presets::from_file(&presets::to_file(&preset))?;
            let Some(path) = desktop.save_file(
                text::files::PRESET_WRITE_TITLE,
                &presets::file_name(&preset),
                text::files::PRESET_FILES,
                "json",
            ) else {
                return Ok(None);
            };
            std::fs::write(&path, presets::to_file(&preset))
                .map_err(|e| AppError::internal(format!("{}: {e}", text::files::WRITING_PRESET)))?;
            Ok(Some(path.display().to_string()))
        })
        .await
    }
}

command! {
    /// Reads a preset from a file the owner chooses in a native dialog.
    /// Answers it, or null when the dialog was cancelled; the page adds it
    /// to the `save_copies.presets` setting. Errors: `setting_out_of_range`
    /// with a sentence when the file cannot be read or is not a preset this
    /// version can use.
    pub async fn file_copy_preset_read<R: Runtime>(; app: AppHandle<R>) -> Option<CopyPreset> {
        let desktop = desktop(&app)?;
        off_main(text::files::SAVING_COPIES, move || {
            let Some(path) = desktop.open_file(text::files::PRESET_READ_TITLE, text::files::PRESET_FILES, "json") else {
                return Ok(None);
            };
            // A preset is a few hundred bytes; anything large is not one.
            let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= 64 * 1024);
            if !small {
                return Err(AppError::new(ErrorCode::SettingOutOfRange, text::files::PRESET_NOT_ONE));
            }
            let text = std::fs::read_to_string(&path)
                .map_err(|_| AppError::new(ErrorCode::SettingOutOfRange, text::files::PRESET_NOT_ONE))?;
            presets::from_file(&text).map(Some)
        })
        .await
    }
}

command! {
    /// Opens the file manager with the first copy of the last Save copies
    /// job selected: the toast's Show in folder. Errors: `file_missing`
    /// when there is none or it is gone, `internal`.
    pub async fn file_copies_reveal<R: Runtime>(; app: AppHandle<R>) -> () {
        let desktop = desktop(&app)?;
        let first = copies_job(&app)?
            .first
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        off_main(text::files::REVEALING, move || {
            let path = first
                .filter(|p| p.exists())
                .ok_or_else(|| AppError::new(ErrorCode::FileMissing, text::files::COPIES_NOTHING_TO_SHOW))?;
            desktop
                .reveal(&path)
                .map_err(|r| AppError::new(ErrorCode::Internal, text::files::reveal_failed(&r)))
        })
        .await
    }
}
