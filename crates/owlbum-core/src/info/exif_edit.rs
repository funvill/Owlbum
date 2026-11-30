//! EXIF values typed in the details panel (`photo_set_exif`, owner's
//! feedback on 0.2.3, issue 280; docs/04-browsing.md, "Editing an EXIF
//! value").
//!
//! Album first, as for every typed value: an edited value is kept in the
//! album's `photo_exif_overrides` table and the file is not touched. The
//! values are written into a file only when it is saved: into the file when
//! its edit is saved, and into Save as copies that keep their metadata
//! (`edit::metadata`, docs/06).
//!
//! Only the tags on [`EDITABLE`] can be changed: text that describes the
//! photo, the date taken, and single numbers and ratios of the exposure.
//! The date taken is the typed date (`photos.date_override`), not a second
//! copy of it. Every other tag says why it cannot be changed
//! ([`ExifLock`]).

use std::collections::HashMap;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::album::{Album, sqlite_error};
use crate::edit::metadata::{TagDir, TagOverride, TagValue};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::info::typed::{self, InfoChanged, InfoPatch};
use crate::text;

#[cfg(test)]
mod tests;

/// The longest text value, in characters.
pub const MAX_TEXT: usize = 1000;

/// How a row's value is changed in the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ExifEdit {
    /// A text box.
    Text,
    /// A text box for a whole number, a decimal or a ratio such as 1/200.
    Number,
    /// The date and time editor of the Taken row: the same typed date.
    Date,
}

/// Why a row's value cannot be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ExifLock {
    /// It describes how the file is stored (sizes, offsets, orientation,
    /// the maker note, links between the tag groups).
    Structure,
    /// A date other than the date taken, which is changed on its own row.
    Date,
    /// A GPS tag: the place is changed in the Place section.
    Place,
    /// The tag could be changed, but Owlbum cannot write EXIF into this
    /// kind of file.
    Format,
    /// The tag could be changed, but the file's value is not one plain
    /// text or number (several values, binary data, or cut short).
    Value,
    /// Owlbum does not change this tag.
    Other,
}

/// The kind of value an editable tag holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// ASCII text.
    Text,
    /// UserComment's text with its character code.
    Comment,
    /// One whole number (SHORT).
    Short,
    /// One ratio of whole numbers (RATIONAL).
    Rational,
    /// One signed ratio (SRATIONAL).
    SRational,
    /// The date taken.
    Date,
}

impl Kind {
    fn edit(self) -> ExifEdit {
        match self {
            Kind::Text | Kind::Comment => ExifEdit::Text,
            Kind::Short | Kind::Rational | Kind::SRational => ExifEdit::Number,
            Kind::Date => ExifEdit::Date,
        }
    }
}

/// One tag that can be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Editable {
    /// `Image` or `Exif`, as `ExifField.group`.
    pub group: &'static str,
    pub tag: u16,
    pub kind: Kind,
}

const fn ed(group: &'static str, tag: u16, kind: Kind) -> Editable {
    Editable { group, tag, kind }
}

/// The tags that can be changed (issue 280).
pub const EDITABLE: [Editable; 15] = [
    ed("Image", 0x010e, Kind::Text),     // ImageDescription
    ed("Image", 0x010f, Kind::Text),     // Make
    ed("Image", 0x0110, Kind::Text),     // Model
    ed("Image", 0x0131, Kind::Text),     // Software
    ed("Image", 0x013b, Kind::Text),     // Artist
    ed("Image", 0x8298, Kind::Text),     // Copyright
    ed("Exif", 0xa434, Kind::Text),      // LensModel
    ed("Exif", 0x9286, Kind::Comment),   // UserComment
    ed("Exif", 0x9003, Kind::Date),      // DateTimeOriginal
    ed("Exif", 0x829a, Kind::Rational),  // ExposureTime
    ed("Exif", 0x829d, Kind::Rational),  // FNumber
    ed("Exif", 0x920a, Kind::Rational),  // FocalLength
    ed("Exif", 0x9204, Kind::SRational), // ExposureBiasValue
    ed("Exif", 0x8827, Kind::Short),     // ISOSpeedRatings
    ed("Exif", 0xa405, Kind::Short),     // FocalLengthIn35mmFilm
];

/// Tags that describe how the file is stored, never changed.
const STRUCTURE: [(&str, u16); 23] = [
    ("Image", 0x0100), // ImageWidth
    ("Image", 0x0101), // ImageLength
    ("Image", 0x0102), // BitsPerSample
    ("Image", 0x0103), // Compression
    ("Image", 0x0106), // PhotometricInterpretation
    ("Image", 0x0111), // StripOffsets
    ("Image", 0x0112), // Orientation
    ("Image", 0x0115), // SamplesPerPixel
    ("Image", 0x0116), // RowsPerStrip
    ("Image", 0x0117), // StripByteCounts
    ("Image", 0x011c), // PlanarConfiguration
    ("Image", 0x014a), // SubIFDs
    ("Image", 0x0201), // JPEGInterchangeFormat
    ("Image", 0x0202), // JPEGInterchangeFormatLength
    ("Image", 0x0213), // YCbCrPositioning
    ("Image", 0x02bc), // XMP
    ("Image", 0x8769), // ExifOffset
    ("Image", 0x8825), // GPSInfo
    ("Exif", 0x927c),  // MakerNote
    ("Exif", 0xa001),  // ColorSpace
    ("Exif", 0xa002),  // PixelXDimension
    ("Exif", 0xa003),  // PixelYDimension
    ("Exif", 0xa005),  // InteroperabilityOffset
];

/// The dates other than the date taken.
const OTHER_DATES: [(&str, u16); 2] = [("Image", 0x0132), ("Exif", 0x9004)];

/// The editable tag `group`/`tag`, if it is one.
pub fn editable(group: &str, tag: u16) -> Option<&'static Editable> {
    EDITABLE.iter().find(|e| e.group == group && e.tag == tag)
}

/// How a row of the EXIF section can be changed, or why not. `fits` says
/// the file's value is one value of the tag's kind, shown whole;
/// `writable` that Owlbum can write EXIF into this kind of file.
pub fn rule(
    group: &str,
    tag: u16,
    fits: bool,
    writable: bool,
) -> (Option<ExifEdit>, Option<ExifLock>) {
    if let Some(e) = editable(group, tag) {
        return if !writable {
            (None, Some(ExifLock::Format))
        } else if !fits {
            (None, Some(ExifLock::Value))
        } else {
            (Some(e.kind.edit()), None)
        };
    }
    let lock = if group == "GPS" {
        ExifLock::Place
    } else if OTHER_DATES.contains(&(group, tag)) {
        ExifLock::Date
    } else if group == "Interop" || STRUCTURE.contains(&(group, tag)) {
        ExifLock::Structure
    } else {
        ExifLock::Other
    };
    (None, Some(lock))
}

/// UserComment's text: its 8-byte character code, then the text. None when
/// the code is not one Owlbum reads (JIS) or the text is not text.
pub fn comment_text(bytes: &[u8]) -> Option<String> {
    let (code, rest) = bytes.split_at_checked(8)?;
    let text = match code {
        b"ASCII\0\0\0" | [0, 0, 0, 0, 0, 0, 0, 0] => String::from_utf8(rest.to_vec()).ok()?,
        b"UNICODE\0" => {
            // The byte order is the block's, which is not known here: the
            // order whose first unit is ASCII is taken.
            let be = rest.first() == Some(&0);
            let units: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| {
                    if be {
                        u16::from_be_bytes(*p)
                    } else {
                        u16::from_le_bytes(*p)
                    }
                })
                .collect();
            String::from_utf16(&units).ok()?
        }
        _ => return None,
    };
    let text = text.trim_end_matches(['\0', ' ']).to_owned();
    (!text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t'))
    .then_some(text)
}

fn invalid(message: &str) -> AppError {
    AppError::new(ErrorCode::InvalidExif, message)
}

/// A ratio as the panel shows one: `n` when the denominator is 1.
fn ratio_text<T: std::fmt::Display + PartialEq + From<u8>>(n: T, d: T) -> String {
    if d == T::from(1) {
        n.to_string()
    } else {
        format!("{n}/{d}")
    }
}

/// A number typed as a whole number, a decimal (`2.8`) or a ratio
/// (`1/200`), as numerator and denominator. Decimals keep up to 6 places.
fn parse_ratio(typed: &str) -> Option<(i64, i64)> {
    let typed = typed.trim();
    let (neg, body) = match typed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, typed.strip_prefix('+').unwrap_or(typed)),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (n, d) = if let Some((a, b)) = body.split_once('/') {
        let (a, b) = (a.trim(), b.trim());
        if !digits(a) || !digits(b) {
            return None;
        }
        (a.parse::<i64>().ok()?, b.parse::<i64>().ok()?)
    } else if let Some((a, b)) = body.split_once('.') {
        if !(digits(a) || a.is_empty()) || !digits(b) || b.len() > 6 {
            return None;
        }
        let scale = 10i64.pow(u32::try_from(b.len()).ok()?);
        let whole = if a.is_empty() {
            0
        } else {
            a.parse::<i64>().ok()?
        };
        (
            whole
                .checked_mul(scale)?
                .checked_add(b.parse::<i64>().ok()?)?,
            scale,
        )
    } else {
        if !digits(body) {
            return None;
        }
        (body.parse::<i64>().ok()?, 1)
    };
    if d == 0 {
        return None;
    }
    Some((if neg { -n } else { n }, d))
}

/// A typed value checked against `kind`: the text stored (written as the
/// panel shows the file's values, so an equal value is seen to be equal)
/// and the value written into a file. The date has its own rules.
pub fn parse(kind: Kind, typed: &str) -> Result<(String, TagValue), &'static str> {
    match kind {
        Kind::Text | Kind::Comment => {
            let t = typed.trim();
            if t.chars().count() > MAX_TEXT {
                return Err(text::photo::EXIF_TOO_LONG);
            }
            if t.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
                return Err(text::photo::EXIF_CONTROL);
            }
            let value = if kind == Kind::Text {
                TagValue::Ascii(t.to_owned())
            } else {
                TagValue::Comment(t.to_owned())
            };
            Ok((t.to_owned(), value))
        }
        Kind::Short => {
            let n: u16 = typed
                .trim()
                .parse()
                .map_err(|_| text::photo::EXIF_WHOLE_NUMBER)?;
            Ok((n.to_string(), TagValue::Short(n)))
        }
        Kind::Rational => {
            let (n, d) = parse_ratio(typed).ok_or(text::photo::EXIF_NUMBER)?;
            let (n, d) = (
                u32::try_from(n).map_err(|_| text::photo::EXIF_NUMBER)?,
                u32::try_from(d).map_err(|_| text::photo::EXIF_NUMBER)?,
            );
            Ok((ratio_text(n, d), TagValue::Rational(n, d)))
        }
        Kind::SRational => {
            let (n, d) = parse_ratio(typed).ok_or(text::photo::EXIF_NUMBER)?;
            let (n, d) = (
                i32::try_from(n).map_err(|_| text::photo::EXIF_NUMBER)?,
                i32::try_from(d).map_err(|_| text::photo::EXIF_NUMBER)?,
            );
            Ok((ratio_text(n, d), TagValue::SRational(n, d)))
        }
        Kind::Date => Err(text::photo::INVALID_DATE),
    }
}

/// The overrides of photo `id`, keyed by group and tag.
pub fn stored(conn: &Connection, id: i64) -> AppResult<HashMap<(String, u16), String>> {
    let failed = sqlite_error(text::photo::READING_DETAIL);
    let mut st = conn
        .prepare_cached("SELECT grp, tag, value FROM photo_exif_overrides WHERE photo_id = ?1")
        .map_err(&failed)?;
    let rows = st
        .query_map([id], |r| {
            Ok((
                (
                    r.get::<_, String>(0)?,
                    u16::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                ),
                r.get::<_, String>(2)?,
            ))
        })
        .and_then(|rows| rows.collect::<Result<HashMap<_, _>, _>>())
        .map_err(&failed)?;
    Ok(rows)
}

/// What a saved file of photo `id` gets written over its EXIF: the stored
/// overrides and, when a date is typed, DateTimeOriginal. A stored value
/// that no longer checks is left out.
pub fn file_overrides(conn: &Connection, id: i64) -> AppResult<Vec<TagOverride>> {
    let mut out: Vec<TagOverride> = stored(conn, id)?
        .into_iter()
        .filter_map(|((group, tag), value)| {
            let e = editable(&group, tag)?;
            let (_, value) = parse(e.kind, &value).ok()?;
            Some(TagOverride {
                dir: if group == "Image" {
                    TagDir::Main
                } else {
                    TagDir::Exif
                },
                tag,
                value,
            })
        })
        .collect();
    let date: Option<String> = conn
        .query_row(
            "SELECT date_override FROM photos WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    if let Some(d) = date {
        // `YYYY-MM-DDTHH:MM:SS` as EXIF writes it: `YYYY:MM:DD HH:MM:SS`.
        let exif = d.replacen('-', ":", 2).replace('T', " ");
        out.push(TagOverride {
            dir: TagDir::Exif,
            tag: 0x9003,
            value: TagValue::Ascii(exif),
        });
    }
    out.sort_by_key(|o| (o.dir == TagDir::Exif, o.tag));
    Ok(out)
}

/// [`file_overrides`] read from the album; none when it cannot be read
/// (the file is then saved with its own values).
pub fn overrides_of(album: &Album, id: i64) -> Vec<TagOverride> {
    album
        .db()
        .read(move |conn| file_overrides(conn, id))
        .unwrap_or_default()
}

/// `photo_set_exif(id, group, tag, value)`: keeps `value` as photo `id`'s
/// value of EXIF tag `group`/`tag`, or with null goes back to the file's
/// value. The file is not touched. `file_value` is the file's own value of
/// the tag, as the EXIF section reads it: a value equal to it stores
/// nothing. The date taken is the typed date (`photo_set_info`'s
/// `date_override`), with its rules and undo step.
///
/// Errors: `view_only`; `invalid_exif` for a tag that cannot be changed or
/// a value that breaks its kind's rules; `invalid_date`. Answers as
/// `photo_set_info` does; the caller sends `album_changed` with reason
/// `info` when it changed.
pub fn set_exif(
    album: &Album,
    id: i64,
    group: &str,
    tag: u16,
    file_value: &str,
    value: Option<String>,
) -> AppResult<InfoChanged> {
    if album.is_view_only() {
        return Err(AppError::new(ErrorCode::ViewOnly, text::photo::VIEW_ONLY));
    }
    let e = *editable(group, tag).ok_or_else(|| invalid(text::photo::EXIF_NOT_EDITABLE))?;
    if e.kind == Kind::Date {
        let patch = InfoPatch {
            date_override: Some(value),
            ..InfoPatch::default()
        };
        return typed::set_info(album, vec![id], patch);
    }
    let stored = match value {
        Some(typed) => {
            let (stored, _) = parse(e.kind, &typed).map_err(invalid)?;
            (stored != file_value).then_some(stored)
        }
        None => None,
    };
    let group = e.group;
    let changed = album.db().write(move |tx| {
        let failed = sqlite_error(text::album::WRITING_DATABASE);
        let before: Option<String> = tx
            .query_row(
                "SELECT value FROM photo_exif_overrides WHERE photo_id = ?1 AND grp = ?2 AND tag = ?3",
                params![id, group, tag],
                |r| r.get(0),
            )
            .ok();
        if before == stored {
            return Ok(false);
        }
        match &stored {
            Some(v) => tx.execute(
                "INSERT OR REPLACE INTO photo_exif_overrides (photo_id, grp, tag, value)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, group, tag, v],
            ),
            None => tx.execute(
                "DELETE FROM photo_exif_overrides WHERE photo_id = ?1 AND grp = ?2 AND tag = ?3",
                params![id, group, tag],
            ),
        }
        .map_err(&failed)?;
        Ok(true)
    })?;
    Ok(if changed {
        InfoChanged {
            changed: vec![id],
            revision: album.next_revision(),
        }
    } else {
        InfoChanged {
            changed: Vec::new(),
            revision: album.revision(),
        }
    })
}
