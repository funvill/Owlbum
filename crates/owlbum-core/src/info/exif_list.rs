//! Every EXIF tag a photo's file carries, for the details panel's EXIF
//! section and its Copy button: `photo_exif` (docs/04-browsing.md, "EXIF
//! section").
//!
//! The tags are read with `nom-exif`, which the scanner already uses for
//! video tracks: it finds the EXIF block in JPEG, HEIF and AVIF, PNG,
//! WebP, TIFF and the TIFF-based RAW files, CR3 and RAF, and it names
//! every tag it knows. When it finds nothing (a format it does not read,
//! such as JPEG XL), the file's own media handler is asked for its EXIF
//! instead, through Owlbum's small reader, so a tag the scan used is never
//! missing here. The tags of the thumbnail IFD (IFD 1) describe the
//! embedded thumbnail, not the photo, and are left out. The file is read
//! each time the section asks.
//!
//! Each row says whether its value can be changed and how, or why not
//! (issue 280, [`exif_edit`]). A value typed in the album is shown in
//! place of the file's, which the row keeps in `file_value`.

use std::path::Path;
use std::sync::Mutex;

use nom_exif::{EntryValue, ExifTag, IfdIndex, IfdKind, Rational};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::album::Album;
use crate::edit::metadata;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::info::detail::photo_detail;
use crate::info::exif_edit::{self, ExifEdit, ExifLock, Kind};
use crate::info::typed::InfoChanged;
use crate::media::exif::{Dir, Value};
use crate::media::format_by_id;
use crate::scan::memory::Overlay;
use crate::text;

#[cfg(test)]
mod tests;

/// A value longer than this many characters is cut, with "…" after it.
pub const MAX_CHARS: usize = 300;
/// An unreadable (binary) value shows at most this many bytes, in hex.
const MAX_BYTES: usize = 32;

/// One EXIF tag as the details panel lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ExifField {
    /// Where the tag sits: `Image` (IFD 0), `Exif`, `GPS` or `Interop`.
    pub group: String,
    /// The tag's EXIF name, such as `ExposureTime`, or `Tag 0x1234` for
    /// one with no name.
    pub name: String,
    /// The tag's number, such as 0x829a.
    pub tag: u16,
    /// The value as text: numbers, `1/200` for a ratio, text as written,
    /// and bytes that are not text in hex. A value typed in the album
    /// shows here in place of the file's.
    pub value: String,
    /// How the value can be changed; null when it cannot, and `lock` says
    /// why.
    pub edit: Option<ExifEdit>,
    pub lock: Option<ExifLock>,
    /// The file's own value when `value` is one typed in the album (the
    /// row is "changed"); null otherwise.
    pub file_value: Option<String>,
}

impl ExifField {
    fn new(group: &str, name: String, tag: u16, value: String, fits: bool, writable: bool) -> Self {
        let (edit, lock) = exif_edit::rule(group, tag, fits, writable);
        Self {
            group: group.to_owned(),
            name,
            tag,
            value,
            edit,
            lock,
            file_value: None,
        }
    }
}

/// `photo_exif`: the EXIF tags of photo `id`'s file, in file order, with
/// the values typed in the album in place of the file's. Empty when the
/// file has none. `photo_not_found` as for `photo_detail`.
pub fn photo_exif(album: &Album, overlay: &Mutex<Overlay>, id: i64) -> AppResult<Vec<ExifField>> {
    let detail = photo_detail(album, overlay, id)?;
    let mut fields = exif_fields(Path::new(&detail.abs_path), &detail.format);
    let stored = album.db().read(move |conn| exif_edit::stored(conn, id))?;
    for f in &mut fields {
        let typed = match f.edit {
            None => None,
            // The date taken is the typed date, in the form the section
            // shows dates.
            Some(ExifEdit::Date) => detail.date.typed.as_ref().map(|d| d.replace('T', " ")),
            Some(_) => stored.get(&(f.group.clone(), f.tag)).cloned(),
        };
        if let Some(typed) = typed {
            // A date read with its offset compares on the date and time.
            let same =
                f.value == typed || (f.edit == Some(ExifEdit::Date) && f.value.starts_with(&typed));
            if !same {
                f.file_value = Some(std::mem::replace(&mut f.value, typed));
            }
        }
    }
    Ok(fields)
}

/// `photo_set_exif(id, group, tag, value)`: keeps `value` as photo `id`'s
/// value of the tag, or with null goes back to the file's value
/// ([`exif_edit::set_exif`]). Only a tag the file has, and whose row can be
/// changed, is accepted; otherwise `invalid_exif`.
pub fn photo_set_exif(
    album: &Album,
    overlay: &Mutex<Overlay>,
    id: i64,
    group: &str,
    tag: u16,
    value: Option<String>,
) -> AppResult<InfoChanged> {
    if album.is_view_only() {
        return Err(AppError::new(ErrorCode::ViewOnly, text::photo::VIEW_ONLY));
    }
    let detail = photo_detail(album, overlay, id)?;
    let fields = exif_fields(Path::new(&detail.abs_path), &detail.format);
    let field = fields
        .iter()
        .find(|f| f.group == group && f.tag == tag && f.edit.is_some())
        .ok_or_else(|| AppError::new(ErrorCode::InvalidExif, text::photo::EXIF_NOT_EDITABLE))?;
    exif_edit::set_exif(album, id, group, tag, &field.value, value)
}

/// The EXIF tags of the file at `path`, whose registry format id is
/// `format`. A file that cannot be read gives an empty list.
pub fn exif_fields(path: &Path, format: &str) -> Vec<ExifField> {
    let found = read_with_nom_exif(path);
    if !found.is_empty() {
        return found;
    }
    read_with_handler(path, format)
}

fn read_with_nom_exif(path: &Path) -> Vec<ExifField> {
    let Ok(iter) = nom_exif::read_exif_iter(path) else {
        return Vec::new();
    };
    let writable = metadata::can_write_exif(path);
    iter.filter(|e| e.ifd() != IfdIndex::THUMBNAIL)
        .filter_map(|e| {
            let value = e.value()?;
            let tag = e.tag();
            let code = tag.code();
            let name = match tag.tag() {
                Some(t) => t.name().to_owned(),
                None => code_name(code),
            };
            let group = kind_name(e.ifd_kind());
            let comment = match value {
                EntryValue::Undefined(b) if code == 0x9286 => exif_edit::comment_text(b),
                _ => None,
            };
            let text = comment.clone().unwrap_or_else(|| entry_text(value));
            let whole = text.chars().count() <= MAX_CHARS;
            let fits = whole
                && match exif_edit::editable(group, code).map(|e| e.kind) {
                    Some(Kind::Text) => matches!(value, EntryValue::Text(_)),
                    Some(Kind::Comment) => comment.is_some(),
                    Some(Kind::Date) => matches!(
                        value,
                        EntryValue::Text(_)
                            | EntryValue::NaiveDateTime(_)
                            | EntryValue::DateTime(_)
                    ),
                    Some(Kind::Short) => matches!(value, EntryValue::U16(_)),
                    Some(Kind::Rational) => matches!(value, EntryValue::URational(_)),
                    Some(Kind::SRational) => matches!(value, EntryValue::IRational(_)),
                    None => false,
                };
            Some(ExifField::new(group, name, code, cut(text), fits, writable))
        })
        .collect()
}

fn read_with_handler(path: &Path, format: &str) -> Vec<ExifField> {
    let Some(format) = format_by_id(format) else {
        return Vec::new();
    };
    let Some(exif) = format.handler.metadata(path).ok().and_then(|m| m.exif) else {
        return Vec::new();
    };
    exif.tags()
        .iter()
        .map(|(dir, code, value)| {
            let (group, kind) = match dir {
                Dir::Main => ("Image", IfdKind::Tiff),
                Dir::Exif => ("Exif", IfdKind::Exif),
                Dir::Gps => ("GPS", IfdKind::Gps),
            };
            // Owlbum writes no EXIF into the formats only this reader
            // reads, so no row can be changed.
            ExifField::new(
                group,
                ExifTag::from_code_in(kind, *code)
                    .map_or_else(|| code_name(*code), |t| t.name().to_owned()),
                *code,
                cut(value_text(value)),
                false,
                false,
            )
        })
        .collect()
}

fn kind_name(kind: IfdKind) -> &'static str {
    match kind {
        IfdKind::Tiff => "Image",
        IfdKind::Exif => "Exif",
        IfdKind::Gps => "GPS",
        IfdKind::Interop => "Interop",
        _ => "Other",
    }
}

fn code_name(code: u16) -> String {
    format!("Tag 0x{code:04X}")
}

fn ratio<T: Copy + std::fmt::Display + PartialEq + From<u8>>(r: &Rational<T>) -> String {
    if r.denominator() == T::from(1) {
        r.numerator().to_string()
    } else {
        format!("{}/{}", r.numerator(), r.denominator())
    }
}

fn list<T>(items: &[T], one: impl Fn(&T) -> String) -> String {
    items.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// Bytes as text when they are printable ASCII (after any trailing NULs),
/// else as hex, at most [`MAX_BYTES`] of them.
fn bytes_text(bytes: &[u8]) -> String {
    let trimmed = bytes
        .iter()
        .rposition(|&b| b != 0)
        .map_or(&bytes[..0], |end| &bytes[..=end]);
    if !trimmed.is_empty() && trimmed.iter().all(|&b| b == b' ' || b.is_ascii_graphic()) {
        return String::from_utf8_lossy(trimmed).into_owned();
    }
    let shown = bytes
        .iter()
        .take(MAX_BYTES)
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    if bytes.len() > MAX_BYTES {
        format!("{shown} … ({} bytes)", bytes.len())
    } else {
        shown
    }
}

fn entry_text(value: &EntryValue) -> String {
    match value {
        EntryValue::Text(s) => s.trim_end_matches('\0').trim().to_owned(),
        EntryValue::URational(r) => ratio(r),
        EntryValue::IRational(r) => ratio(r),
        EntryValue::NaiveDateTime(d) => d.format("%Y-%m-%d %H:%M:%S").to_string(),
        EntryValue::DateTime(d) => d.format("%Y-%m-%d %H:%M:%S %:z").to_string(),
        EntryValue::Undefined(b) => bytes_text(b),
        EntryValue::URationalArray(v) => list(v, ratio),
        EntryValue::IRationalArray(v) => list(v, ratio),
        EntryValue::U8Array(v) => list(v, u8::to_string),
        EntryValue::U16Array(v) => list(v, u16::to_string),
        EntryValue::U32Array(v) => list(v, u32::to_string),
        other => other.to_string(),
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Text(s) => s.trim().to_owned(),
        Value::Ints(v) => list(v, i64::to_string),
        Value::Ratios(v) => list(v, |&(n, d)| {
            if d == 1 {
                n.to_string()
            } else {
                format!("{n}/{d}")
            }
        }),
    }
}

/// `text` cut to [`MAX_CHARS`] characters, with "…" when cut.
fn cut(text: String) -> String {
    if text.chars().count() <= MAX_CHARS {
        return text;
    }
    let mut short: String = text.chars().take(MAX_CHARS).collect();
    short.push('…');
    short
}
