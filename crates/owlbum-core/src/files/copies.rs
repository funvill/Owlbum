//! Save copies of photos into a folder (docs/06-editing-and-file-actions.md,
//! "Save copies"; owner's feedback, issues 238 and 279): exact copies of
//! the originals, or changed copies (edits drawn, made smaller, kept under
//! a size, turned into JPEG, PNG, WebP or 16-bit TIFF, metadata removed). Nothing in the
//! album changes and no file is ever replaced.
//!
//! Everything here works on paths, so it runs on temp files in `cargo
//! test`; the shell resolves the photos and sends the progress.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{FileFailure, Target};
use crate::edit::PhotoEdit;
use crate::edit::metadata::{self, Kept, TagOverride};
use crate::edit::render::{self, CopySpec};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::info::travel::AlbumInfo;
use crate::media::{MediaFormat, MediaKind, SaveFormat};
use crate::text;
use crate::xmp::{self, Info, Wrapper};

/// What is saved: exact copies, or copies changed by the options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CopyMode {
    /// The files as they are, videos included.
    #[default]
    Original,
    /// Copies changed by the options; videos and animated pictures are
    /// skipped.
    Changed,
}

/// The format of a changed copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CopyFormat {
    /// The photo's own format where Owlbum can write it, else its Save as…
    /// format (RAW and JPEG XL to JPEG; TIFF, BMP and GIF to PNG).
    #[default]
    Keep,
    Jpeg,
    /// PNG, in 16 bits when the photo has them and is not made smaller.
    Png,
    /// Lossless WebP, as an edit saved into a WebP file.
    Webp,
    /// TIFF, always in 16 bits (issue 309).
    Tiff,
}

impl CopyFormat {
    /// The format written, or `None` for the photo's own.
    pub fn written(self) -> Option<SaveFormat> {
        match self {
            CopyFormat::Keep => None,
            CopyFormat::Jpeg => Some(SaveFormat::Jpeg),
            CopyFormat::Png => Some(SaveFormat::Png),
            CopyFormat::Webp => Some(SaveFormat::Webp),
            CopyFormat::Tiff => Some(SaveFormat::Tiff),
        }
    }
}

/// The metadata of a changed copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CopyMetadata {
    /// The original's EXIF and XMP, as an edited photo keeps them.
    #[default]
    Keep,
    /// Without GPS, and without an XMP packet that names a place.
    NoLocation,
    /// No EXIF, XMP or IPTC.
    None,
}

/// The choices of the Save as… dialog, remembered as the setting
/// `save_copies` (docs/02-data.md).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct CopyOptions {
    /// The folder the copies go to; null until one is chosen.
    pub folder: Option<String>,
    pub mode: CopyMode,
    /// Draw each photo's edit into its copy.
    pub edits: bool,
    /// Make the copies smaller: `long_edge` is their longest side.
    pub resize: bool,
    /// The longest side in pixels, 16 to 100,000.
    pub long_edge: u32,
    /// Keep each file under `max_mb`.
    pub limit: bool,
    /// The size limit in megabytes (a million bytes), 1 to 10,000.
    pub max_mb: u32,
    pub format: CopyFormat,
    /// JPEG quality, 50 to 100.
    pub quality: u8,
    pub metadata: CopyMetadata,
    /// The album's info written into a changed copy and into a sidecar
    /// (issue 312).
    pub album: AlbumInfo,
    /// Write a `.xmp` file with the album's info beside each copy.
    pub sidecar: bool,
}

impl Default for CopyOptions {
    fn default() -> Self {
        Self {
            folder: None,
            mode: CopyMode::Original,
            edits: true,
            resize: false,
            long_edge: 2048,
            limit: false,
            max_mb: 20,
            format: CopyFormat::Keep,
            quality: 90,
            metadata: CopyMetadata::Keep,
            album: AlbumInfo::ALL,
            sidecar: false,
        }
    }
}

/// The ranges of the numbers in [`CopyOptions`].
pub const LONG_EDGE: (u32, u32) = (16, 100_000);
pub const MAX_MB: (u32, u32) = (1, 10_000);
pub const QUALITY: (u8, u8) = (50, 100);

impl CopyOptions {
    /// True when every number is in its range.
    pub fn in_range(&self) -> bool {
        (LONG_EDGE.0..=LONG_EDGE.1).contains(&self.long_edge)
            && (MAX_MB.0..=MAX_MB.1).contains(&self.max_mb)
            && (QUALITY.0..=QUALITY.1).contains(&self.quality)
    }

    /// The album info a copy made by these choices carries: none in an
    /// exact copy without a sidecar, and no place with "Remove location
    /// only".
    pub fn album_info(&self) -> AlbumInfo {
        match (self.mode, self.metadata) {
            (CopyMode::Original, _) if !self.sidecar => AlbumInfo::NONE,
            (CopyMode::Original, _) => self.album,
            (_, CopyMetadata::NoLocation) => self.album.without_place(),
            _ => self.album,
        }
    }

    fn max_bytes(&self) -> Option<u64> {
        self.limit.then(|| u64::from(self.max_mb) * 1_000_000)
    }
}

/// One photo to copy.
#[derive(Debug, Clone)]
pub struct CopySource {
    pub path: PathBuf,
    /// The file name.
    pub name: String,
    pub id: i64,
    pub kind: MediaKind,
    pub format: Option<&'static MediaFormat>,
    /// An animated still (it has a duration).
    pub animated: bool,
    /// The stored edit.
    pub edit: Option<PhotoEdit>,
    /// The EXIF values typed in the album (issue 280), written into a copy
    /// that keeps its metadata.
    pub overrides: Vec<TagOverride>,
    /// The album's info to write ([`CopyOptions::album_info`], issue 312).
    pub info: Info,
    /// The place set in the album, when the copy carries the place: it is
    /// written over the camera's GPS position in a copy that keeps its
    /// metadata.
    pub place: Option<(f64, f64)>,
}

impl CopySource {
    /// The photo of `target` with its stored edit, typed EXIF values and
    /// album info.
    pub fn of(
        target: &Target,
        edit: Option<PhotoEdit>,
        overrides: Vec<TagOverride>,
        info: Info,
        place: Option<(f64, f64)>,
    ) -> Self {
        Self {
            path: target.photo.path.clone(),
            name: target.name.clone(),
            id: target.photo.id,
            kind: target.photo.kind,
            format: target.photo.format,
            animated: target.photo.duration_ms.is_some(),
            edit,
            overrides,
            info,
            place,
        }
    }
}

/// `file_save_copies`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
pub struct SavedCopies {
    /// Copies written.
    pub saved: u32,
    /// Videos and animated pictures left out of changed copies.
    pub skipped: u32,
    /// The photos that could not be copied, each with its message.
    pub failed: Vec<FileFailure>,
    /// Cancel stopped the job before every photo was done.
    pub cancelled: bool,
    /// The first copy written, for Show in folder; never sent to the page.
    #[serde(skip)]
    #[ts(skip)]
    pub first: Option<PathBuf>,
}

/// `file_copies_progress`: sent as each photo starts and once at the end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CopiesProgress {
    /// Photos finished.
    pub done: u32,
    pub total: u32,
    /// The file name being copied; null at the end.
    pub current: Option<String>,
}

impl crate::events::Event for CopiesProgress {
    const NAME: &'static str = "file_copies_progress";
}

/// The registry row that is written as `format` itself: the one saved in
/// place when several are written as it.
fn own_format(format: SaveFormat) -> Option<&'static MediaFormat> {
    crate::media::FORMATS
        .iter()
        .filter(|f| f.caps.save_as == format && f.kind != MediaKind::Video)
        .max_by_key(|f| f.caps.edit_in_place)
}

/// The format a file already is, among those Owlbum writes.
fn written_as(format: &MediaFormat) -> Option<SaveFormat> {
    let save = format.caps.save_as;
    (own_format(save).map(|f| f.id) == Some(format.id)).then_some(save)
}

/// The default extension of a written format, with the dot.
fn extension_of(format: SaveFormat) -> &'static str {
    if format == SaveFormat::Tiff {
        // No format is saved in place as TIFF, so no row is written as it.
        return ".tif";
    }
    own_format(format).map_or("", |f| f.extensions[0])
}

/// `name` split into its stem and its extension (with the dot, or empty).
fn split_name(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// The most numbered names tried for one copy.
const MAX_NAMES: u32 = 10_000;

/// `stem.ext`, then `stem (2).ext` and so on.
fn numbered(stem: &str, ext: &str, n: u32) -> String {
    if n <= 1 {
        format!("{stem}{ext}")
    } else {
        format!("{stem} ({n}){ext}")
    }
}

/// Creates the first free name in `dir`, never over a file that is there,
/// and fills it with `fill`. A failure removes the new file. Answers its
/// path.
fn write_new(
    dir: &Path,
    stem: &str,
    ext: &str,
    modified: Option<SystemTime>,
    fill: &dyn Fn(&mut fs::File) -> io::Result<()>,
) -> Result<PathBuf, String> {
    for n in 1..=MAX_NAMES {
        let path = dir.join(numbered(stem, ext, n));
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        };
        if let Err(e) = fill(&mut file).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(e.to_string());
        }
        if let Some(t) = modified {
            let _ = file.set_modified(t);
        }
        return Ok(path);
    }
    Err(text::files::NO_FREE_NAME.to_owned())
}

/// An exact copy of `item` in `dir`.
fn copy_exact(
    item: &CopySource,
    dir: &Path,
    modified: Option<SystemTime>,
) -> Result<PathBuf, String> {
    let (stem, ext) = split_name(&item.name);
    write_new(dir, stem, ext, modified, &|out| {
        let mut src = fs::File::open(&item.path)?;
        io::copy(&mut src, out).map(|_| ())
    })
}

/// What one photo came to.
enum Outcome {
    Saved(PathBuf),
    Skipped,
}

/// `item`'s file with its EXIF block rewritten with the typed values of
/// `kept` and its XMP packet replaced by `kept`'s, every other byte as it
/// was. None when it cannot be done in
/// place (no block to replace, a TIFF-structured file) or the result is
/// over `max_bytes`: the copy is then drawn and encoded instead.
fn with_typed_exif(item: &CopySource, kept: &Kept, max_bytes: Option<u64>) -> Option<Vec<u8>> {
    let mut out = fs::read(&item.path).ok()?;
    if kept.has_overrides() {
        out = metadata::replace_exif(&out, &kept.exif_overridden()?)?;
    }
    if kept.has_info() {
        // The album's info (issue 312): the packet is put in or replaced.
        out = metadata::replace_xmp(&out, kept.xmp.as_deref()?)
            .or_else(|| metadata::replace_xmp(&out, kept.xmp_within(60_000)?))?;
    }
    let fits = max_bytes.is_none_or(|m| u64::try_from(out.len()).is_ok_and(|n| n <= m));
    fits.then_some(out)
}

/// Copies one photo by `opts` into `dir`.
fn copy_one(item: &CopySource, opts: &CopyOptions, dir: &Path) -> Result<Outcome, String> {
    let meta = fs::metadata(&item.path).map_err(|e| e.to_string())?;
    let modified = meta.modified().ok();
    if opts.mode == CopyMode::Original {
        let saved = copy_exact(item, dir, modified)?;
        write_sidecar(item, opts, &saved);
        return Ok(Outcome::Saved(saved));
    }
    let format = match item.format {
        Some(f) if item.kind != MediaKind::Video && !item.animated => f,
        _ => return Ok(Outcome::Skipped),
    };
    let edit = if opts.edits { item.edit.as_ref() } else { None };
    let target = opts
        .format
        .written()
        .unwrap_or_else(|| written_as(format).unwrap_or(format.caps.save_as));
    let max_bytes = opts.max_bytes();
    let too_big = max_bytes.is_some_and(|m| meta.len() > m);
    let same_format = written_as(format) == Some(target);
    let unchanged = edit.is_none()
        && !opts.resize
        && !too_big
        && same_format
        && opts.metadata == CopyMetadata::Keep;
    let kept = match opts.metadata {
        CopyMetadata::Keep => metadata::read(&item.path)
            .with_overrides(item.overrides.clone())
            .with_place(item.place),
        CopyMetadata::NoLocation => metadata::read(&item.path)
            .without_location()
            .with_overrides(item.overrides.clone()),
        CopyMetadata::None => Kept::default(),
    }
    .with_info(&item.info);
    let done = |saved: PathBuf| {
        write_sidecar(item, opts, &saved);
        Outcome::Saved(saved)
    };
    if unchanged {
        if !kept.has_overrides() && !kept.has_info() {
            return copy_exact(item, dir, modified).map(done);
        }
        // Only the typed EXIF values and the album's info change: the
        // original's bytes with its EXIF block and XMP packet replaced,
        // the pixels untouched (issues 280 and 312).
        if let Some(bytes) = with_typed_exif(item, &kept, max_bytes) {
            let (stem, ext) = split_name(&item.name);
            return write_new(dir, stem, ext, modified, &|out| {
                io::Write::write_all(out, &bytes)
            })
            .map(done);
        }
    }
    let identity = PhotoEdit::default();
    let spec = CopySpec {
        edit: edit.unwrap_or(&identity),
        target,
        quality: opts.quality,
        long_edge: opts.resize.then_some(opts.long_edge),
        max_bytes,
        kept: &kept,
    };
    let bytes = render::render_copy(&item.path, format, &spec).map_err(|e| e.message)?;
    let (stem, own_ext) = split_name(&item.name);
    let ext = if same_format && !own_ext.is_empty() {
        own_ext
    } else {
        extension_of(target)
    };
    write_new(dir, stem, ext, modified, &|out| {
        io::Write::write_all(out, &bytes)
    })
    .map(done)
}

/// Writes `<copy's file name>.xmp` beside `copy` when the sidecar choice
/// is on and the photo has info. A sidecar that cannot be written does
/// not fail the copy, and a file with that name is never replaced.
fn write_sidecar(item: &CopySource, opts: &CopyOptions, copy: &Path) {
    if !opts.sidecar {
        return;
    }
    let Some(packet) = xmp::alone(&item.info, Wrapper::Sidecar) else {
        return;
    };
    let mut name = copy.file_name().unwrap_or_default().to_os_string();
    name.push(".xmp");
    let path = copy.with_file_name(name);
    if let Ok(mut f) = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        let _ = io::Write::write_all(&mut f, &packet);
    }
}

/// The folder of `opts`, made when it is not there.
///
/// # Errors
///
/// `not_a_folder` when none was chosen or it cannot be made.
pub fn folder_of(opts: &CopyOptions) -> AppResult<PathBuf> {
    let folder = opts
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .ok_or_else(|| AppError::new(ErrorCode::NotAFolder, text::files::COPIES_NO_FOLDER))?;
    let dir = PathBuf::from(folder);
    fs::create_dir_all(&dir).map_err(|e| {
        AppError::new(
            ErrorCode::NotAFolder,
            text::files::copies_folder_failed(&e.to_string()),
        )
    })?;
    if !dir.is_dir() {
        return Err(AppError::new(
            ErrorCode::NotAFolder,
            text::files::copies_folder_failed(text::files::COPIES_NO_FOLDER),
        ));
    }
    Ok(dir)
}

/// Saves copies of `items` by `opts`, one after another, in the order
/// given (docs/06, "Save copies"). `stop` set stops the job before the
/// next photo. `progress` hears each photo start and the end.
///
/// # Errors
///
/// `setting_out_of_range` for a number out of its range; `not_a_folder`
/// when the folder cannot be used. A photo that fails is in the answer's
/// `failed`, and the job goes on.
pub fn save_copies(
    items: &[CopySource],
    opts: &CopyOptions,
    stop: &AtomicBool,
    progress: &dyn Fn(CopiesProgress),
) -> AppResult<SavedCopies> {
    if !opts.in_range() {
        return Err(AppError::new(
            ErrorCode::SettingOutOfRange,
            text::files::COPIES_BAD_OPTIONS,
        ));
    }
    let dir = folder_of(opts)?;
    let total = u32::try_from(items.len()).unwrap_or(u32::MAX);
    let mut out = SavedCopies::default();
    let mut done = 0u32;
    for item in items {
        if stop.load(Ordering::SeqCst) {
            out.cancelled = true;
            break;
        }
        progress(CopiesProgress {
            done,
            total,
            current: Some(item.name.clone()),
        });
        match copy_one(item, opts, &dir) {
            Ok(Outcome::Saved(path)) => {
                out.saved += 1;
                out.first.get_or_insert(path);
            }
            Ok(Outcome::Skipped) => out.skipped += 1,
            Err(reason) => out.failed.push(FileFailure {
                id: item.id,
                name: item.name.clone(),
                message: text::files::copy_failed(&reason),
            }),
        }
        done += 1;
    }
    progress(CopiesProgress {
        done,
        total,
        current: None,
    });
    Ok(out)
}

#[cfg(test)]
mod tests;
