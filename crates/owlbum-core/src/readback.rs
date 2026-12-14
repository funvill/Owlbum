//! Reading info back from files: the XMP packet inside a picture and the
//! sidecar file beside a photo (docs/02-data.md, "Info that travels with
//! the files", issue 312).
//!
//! One rule for both. The **first time** Owlbum sees a packet, its values
//! fill fields that are empty; nothing typed in the album is replaced. A
//! packet that **changed later** (its hash differs from the one Owlbum
//! last read or wrote) was changed by another program: the properties it
//! holds replace the album's values. A property that is absent changes
//! nothing.
//!
//! Runs at the end of every scan, off the page's thread. The changes are
//! not on the undo list.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{Connection, OptionalExtension as _};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;

use crate::album::Album;
use crate::edit::metadata;
use crate::error::AppResult;
use crate::info::fields::{self, Field, FieldKind};
use crate::info::travel::{AlbumInfo, fields_of, gather, prop_of};
use crate::info::typed::{InfoPatch, MAX_NAME_CHARS, set_info_step};
use crate::media::exif::Dir;
use crate::media::registry::{self, Identified};
use crate::regions;
use crate::scan::walk::Listed;
use crate::sidecar;
use crate::text;
use crate::xmp::{self, Info, Prop};

/// How much of a picture file is read to find its own packet. The files
/// that carry one Owlbum can find keep it near the start, but for a WebP
/// larger than this, which keeps it at the end and is not read.
const HEAD: u64 = 256 * 1024;
/// Stamps written in one transaction.
const BATCH: usize = 200;

/// `info_read_back`: sent after a scan that took info from files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct InfoReadBack {
    /// Photos whose info changed.
    pub photos: u32,
}

impl crate::events::Event for InfoReadBack {
    const NAME: &'static str = "info_read_back";
}

/// A rating of this much or more sets the star.
const STAR_FROM: u8 = 4;

struct Now {
    title: Option<String>,
    notes: Option<String>,
    place_name: Option<String>,
    loc: Option<(f64, f64)>,
    gps: Option<(f64, f64)>,
    star: bool,
    people: Vec<String>,
    own: BTreeMap<String, Vec<String>>,
    fields: Vec<Field>,
    /// What Owlbum would write for the photo now ([`gather`]).
    mine: Info,
}

impl Now {
    /// What the album holds for field `f`.
    fn held(&self, f: &Field) -> Vec<String> {
        match f.id.as_str() {
            fields::TITLE => self.title.clone().into_iter().collect(),
            fields::NOTES => self.notes.clone().into_iter().collect(),
            fields::PLACE_NAME => self.place_name.clone().into_iter().collect(),
            id => self.own.get(id).cloned().unwrap_or_default(),
        }
    }
}

fn now(conn: &Connection, id: i64) -> Option<Now> {
    let pair = |a: Option<f64>, b: Option<f64>| a.zip(b);
    let mut out = conn
        .query_row(
            "SELECT title, notes, loc_name, loc_lat, loc_lon, gps_lat, gps_lon, star
               FROM photos WHERE id = ?1 AND missing = 0",
            [id],
            |r| {
                Ok(Now {
                    title: r.get(0)?,
                    notes: r.get(1)?,
                    place_name: r.get(2)?,
                    loc: pair(r.get(3)?, r.get(4)?),
                    gps: pair(r.get(5)?, r.get(6)?),
                    star: r.get::<_, i64>(7)? != 0,
                    people: Vec::new(),
                    own: BTreeMap::new(),
                    fields: Vec::new(),
                    mine: Info::default(),
                })
            },
        )
        .optional()
        .ok()
        .flatten()?;
    out.people = conn
        .prepare_cached(
            "SELECT p.name FROM photo_people pp JOIN people p ON p.id = pp.person_id
              WHERE pp.photo_id = ?1",
        )
        .and_then(|mut st| {
            st.query_map([id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<String>>>()
        })
        .unwrap_or_default();
    out.own = fields::values(conn, id).unwrap_or_default();
    out.fields = fields_of(conn);
    out.mine = gather(conn, id, AlbumInfo::ALL);
    Some(out)
}

/// One line, at most as long as a short field holds.
fn short(v: &str) -> String {
    v.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(fields::MAX_SHORT_CHARS)
        .collect()
}

/// The values a field of the owner's takes from what a packet holds.
fn own_values(f: &Field, found: &[String]) -> Vec<String> {
    let choice = |v: &str| {
        f.choices
            .iter()
            .find(|c| c.eq_ignore_ascii_case(v.trim()))
            .cloned()
    };
    match f.kind {
        FieldKind::Short => found.first().map(|v| short(v)).into_iter().collect(),
        FieldKind::Long => found
            .first()
            .map(|v| v.trim().to_string())
            .into_iter()
            .collect(),
        FieldKind::One => found.first().and_then(|v| choice(v)).into_iter().collect(),
        FieldKind::Many => {
            // A text property holds the picks joined by commas.
            let mut out: Vec<String> = Vec::new();
            for v in found.iter().flat_map(|v| v.split(',')) {
                if let Some(c) = choice(v)
                    && !out.contains(&c)
                {
                    out.push(c);
                }
            }
            out
        }
    }
    .into_iter()
    .filter(|v| !v.is_empty())
    .collect()
}

fn far(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() > 1e-5 || (a.1 - b.1).abs() > 1e-5
}

/// The change to photo `now` that `info` asks for: `photo_set_info`'s
/// patch as JSON, empty when there is none.
fn patch_of(now: &Now, info: &Info, replace: bool) -> Map<String, Value> {
    let mut patch = Map::new();
    let mut own = Map::new();
    let mut place_name: Option<String> = None;
    // The first field written as a property takes what the packet holds.
    let mut taken: Vec<Prop> = Vec::new();
    let takes = |held: bool| replace || !held;
    for f in now.fields.iter().filter(|f| f.enabled) {
        let found: Vec<String> = match prop_of(&f.property) {
            Some(p) if taken.contains(&p) => continue,
            Some(p) => {
                taken.push(p);
                // Owlbum writes more under a property than the field
                // holds (a model's keywords beside the typed ones). Those
                // come back in a file Owlbum wrote and are nobody's typing.
                let held = now.held(f);
                let derived = |v: &String| now.mine.list(p).contains(v) && !held.contains(v);
                info.list(p)
                    .iter()
                    .filter(|v| !derived(v))
                    .cloned()
                    .collect()
            }
            None => info
                .fields
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case(&f.name) || *name == f.id)
                .map(|(_, v)| v.clone())
                .collect(),
        };
        if found.is_empty() {
            continue;
        }
        match f.id.as_str() {
            fields::TITLE => {
                let v = short(&found[0]);
                if !v.is_empty() && takes(now.title.is_some()) && now.title.as_deref() != Some(&v) {
                    patch.insert("title".into(), json!(v));
                }
            }
            fields::NOTES => {
                let v = found[0].trim();
                if !v.is_empty() && takes(now.notes.is_some()) && now.notes.as_deref() != Some(v) {
                    patch.insert("notes".into(), json!(v));
                }
            }
            fields::PLACE_NAME => place_name = Some(short(&found[0])).filter(|v| !v.is_empty()),
            id => {
                let values = own_values(f, &found);
                let held = now.own.get(id).cloned().unwrap_or_default();
                if !values.is_empty() && takes(!held.is_empty()) && values != held {
                    own.insert(id.to_owned(), json!(values));
                }
            }
        }
    }
    if !own.is_empty() {
        patch.insert("fields".into(), Value::Object(own));
    }
    let rated = info
        .text(Prop::Rating)
        .and_then(|r| r.trim().parse::<f64>().ok())
        .is_some_and(|r| r >= f64::from(STAR_FROM));
    if rated && !now.star {
        patch.insert("star".into(), json!(true));
    }
    // Names are only added: a packet never takes a person out.
    let mut people = now.people.clone();
    for name in info.list(Prop::People) {
        let name = short(name);
        if !name.is_empty()
            && name.chars().count() <= MAX_NAME_CHARS
            && !people.iter().any(|p| p.eq_ignore_ascii_case(&name))
        {
            people.push(name);
        }
    }
    if people.len() > now.people.len() {
        patch.insert("people".into(), json!(people));
    }
    // The place: a name needs coordinates, the album's or the packet's.
    let here = now.loc.or(now.gps);
    let there = info.gps();
    let spot = if replace {
        there.or(here)
    } else {
        here.or(there)
    };
    if let Some(spot) = spot {
        let name = match (&now.place_name, &place_name) {
            (Some(held), Some(found)) if replace && held != found => Some(found.clone()),
            (None, Some(found)) => Some(found.clone()),
            (held, _) => held.clone(),
        };
        let moved = here.is_none_or(|h| far(h, spot));
        if moved || name != now.place_name {
            patch.insert(
                "location".into(),
                json!({ "lat": spot.0, "lon": spot.1, "name": name }),
            );
        }
    }
    patch
}

/// Takes `info` into photo `id`: filling empty fields, or with `replace`
/// taking every value the packet holds. Answers true when the photo's info
/// changed. A value the album refuses changes nothing.
pub fn apply(album: &Album, id: i64, info: &Info, replace: bool) -> bool {
    if info.is_empty() || album.is_view_only() {
        return false;
    }
    let Ok(Some(now)) = album.db().read(move |conn| Ok(now(conn, id))) else {
        return false;
    };
    let patch = patch_of(&now, info, replace);
    if patch.is_empty() {
        return false;
    }
    let Ok(patch) = serde_json::from_value::<InfoPatch>(Value::Object(patch)) else {
        return false;
    };
    set_info_step(album, vec![id], patch).is_ok_and(|(changed, _)| !changed.changed.is_empty())
}

/// A parser upgrade may discover names in an otherwise unchanged packet;
/// it must not replay old titles or places over the owner's later edits.
fn apply_people(album: &Album, id: i64, info: &Info) -> bool {
    let mut names = Info::default();
    for name in info.list(Prop::People) {
        names.add(Prop::People, name);
    }
    apply(album, id, &names, false)
}

/// The EXIF orientation of the picture at `path`; 1 when it has none.
fn orientation_of(path: &Path) -> i64 {
    let mut head = Vec::new();
    let read = fs::File::open(path).and_then(|f| f.take(HEAD).read_to_end(&mut head));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    match read.ok().and_then(|_| registry::identify(&name, &head)) {
        Some(Identified::Format(f)) => f
            .handler
            .metadata(path)
            .ok()
            .and_then(|m| m.exif?.int(Dir::Main, 0x0112))
            .unwrap_or(1),
        _ => 1,
    }
}

/// Takes where `packet` says the photo's named faces are (issue 330), from
/// the picture at `path`. Apart from [`apply`]: the names may all be known
/// and the places not.
fn apply_faces(album: &Album, id: i64, packet: &[u8], path: &Path, replace: bool) -> bool {
    let mut faces = xmp::faces(packet);
    for f in &mut faces {
        f.name = short(&f.name);
    }
    if faces.is_empty() {
        return false;
    }
    let orientation = orientation_of(path);
    album
        .write_photos(move |tx, touched| {
            let changed = regions::faces::take(tx, id, &faces, orientation, replace)?;
            if changed {
                touched.photo(id);
            }
            Ok(changed)
        })
        .unwrap_or(false)
}

/// The XMP packet in the first [`HEAD`] bytes of the picture at `path`.
fn own_packet(path: &Path) -> Option<Vec<u8>> {
    let mut head = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(HEAD)
        .read_to_end(&mut head)
        .ok()?;
    metadata::xmp_of(&head).filter(|p| p.len() <= xmp::MAX_PACKET)
}

struct Unread {
    id: i64,
    rel_path: String,
    file_key: String,
    seen: bool,
    hash: Option<String>,
    /// The photo has a sidecar Owlbum has read, which wins over the
    /// picture's own packet.
    sided: bool,
    old_parser: bool,
    /// The parser that read it last took the names of faces already.
    names_read: bool,
}

fn unread(album: &Album) -> AppResult<Vec<Unread>> {
    album.db().read(|conn| {
        // Every still: which formats carry a packet Owlbum can find is
        // told from the file's first bytes ([`metadata::xmp_of`]).
        let rows = conn
            .prepare(
                "SELECT id, rel_path, file_key, xmp_key IS NOT NULL, xmp_hash,
                        sidecar_hash IS NOT NULL,
                        substr(coalesce(xmp_key, ''), 1, length(?1)) != ?1,
                        substr(coalesce(xmp_key, ''), 1, length(?2)) = ?2
                   FROM photos
                  WHERE missing = 0 AND scan_error IS NULL AND kind = 'image'
                    AND xmp_key IS NOT (?1 || file_key)",
            )
            .and_then(|mut st| {
                st.query_map([xmp::READ_STAMP, xmp::NAMES_STAMP], |r| {
                    Ok(Unread {
                        id: r.get(0)?,
                        rel_path: r.get(1)?,
                        file_key: r.get(2)?,
                        seen: r.get(3)?,
                        hash: r.get(4)?,
                        sided: r.get(5)?,
                        old_parser: r.get(6)?,
                        names_read: r.get(7)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<Unread>>>()
            })
            .map_err(crate::album::sqlite_error(text::album::READING_DATABASE))?;
        Ok(rows)
    })
}

/// (id, column a, column b) rows to stamp.
type Stamps = Vec<(i64, Option<String>, Option<String>)>;

fn stamp(album: &Album, sql: &'static str, rows: Stamps) {
    if rows.is_empty() {
        return;
    }
    let _ = album.db().write(move |tx| {
        let mut st = tx
            .prepare_cached(sql)
            .map_err(crate::album::sqlite_error(text::album::WRITING_DATABASE))?;
        for (id, a, b) in &rows {
            st.execute(rusqlite::params![id, a, b])
                .map_err(crate::album::sqlite_error(text::album::WRITING_DATABASE))?;
        }
        Ok(())
    });
}

/// Reads the own packet of every picture whose file Owlbum has not read
/// it from yet. Answers the photos changed.
fn embedded(
    album: &Album,
    cancel: &AtomicBool,
    progress: Option<&crate::scan::progress::Progress>,
) -> u32 {
    const SQL: &str = "UPDATE photos SET xmp_key = ?2, xmp_hash = ?3 WHERE id = ?1";
    let Ok(rows) = unread(album) else {
        return 0;
    };
    let root = album.location().root.clone();
    let scope = album.location().scope.clone();
    // A scoped open touches no row outside its folder.
    let rows: Vec<_> = rows
        .into_iter()
        .filter(|r| crate::scan::walk::is_under(&r.rel_path, &scope))
        .collect();
    if let Some(p) = progress {
        p.stage(crate::scan::ScanPhase::ReadBack, rows.len());
    }
    let mut changed = 0;
    let mut stamps: Stamps = Vec::new();
    for row in rows {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        if let Some(p) = progress {
            p.step();
        }
        let path = root.join(&row.rel_path);
        let packet = own_packet(&path);
        let hash = packet.as_deref().map(sidecar::hash_of);
        if let Some(packet) = &packet {
            let info = xmp::read(packet);
            let updated = if !row.seen || hash != row.hash {
                let replace = row.seen && !row.sided;
                apply(album, row.id, &info, replace)
                    | apply_faces(album, row.id, packet, &path, replace)
            } else if row.old_parser {
                (!row.names_read && apply_people(album, row.id, &info))
                    | apply_faces(album, row.id, packet, &path, false)
            } else {
                false
            };
            changed += u32::from(updated);
        }
        stamps.push((
            row.id,
            Some(format!("{}{}", xmp::READ_STAMP, row.file_key)),
            hash,
        ));
        if stamps.len() >= BATCH {
            stamp(album, SQL, std::mem::take(&mut stamps));
        }
    }
    stamp(album, SQL, stamps);
    changed
}

/// Reads the sidecars the walk found whose size or time is not the one
/// Owlbum last saw. Answers the photos changed.
fn sidecars(album: &Album, found: &[Listed], cancel: &AtomicBool) -> u32 {
    const SQL: &str = "UPDATE photos SET sidecar_stamp = ?2, sidecar_hash = ?3 WHERE id = ?1";
    if found.is_empty() {
        return 0;
    }
    let paths: Vec<String> = found
        .iter()
        .filter_map(|f| sidecar::photo_of(&f.rel_path).map(str::to_owned))
        .collect();
    let Ok(known) = album.db().read(move |conn| {
        let mut st = conn
            .prepare_cached(
                "SELECT id, sidecar_stamp, sidecar_hash FROM photos
                  WHERE rel_path = ?1 AND missing = 0",
            )
            .map_err(crate::album::sqlite_error(text::album::READING_DATABASE))?;
        let mut out = BTreeMap::new();
        for path in paths {
            let row = st
                .query_row([&path], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                })
                .optional()
                .map_err(crate::album::sqlite_error(text::album::READING_DATABASE))?;
            if let Some(row) = row {
                out.insert(path, row);
            }
        }
        Ok(out)
    }) else {
        return 0;
    };
    let root = album.location().root.clone();
    let mut changed = 0;
    let mut stamps: Stamps = Vec::new();
    for file in found {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let Some((id, stamp_seen, hash_seen)) =
            sidecar::photo_of(&file.rel_path).and_then(|p| known.get(p))
        else {
            continue;
        };
        let stamp_now = sidecar::stamp(file.size, file.mtime_ms);
        if stamp_seen.as_deref() == Some(&stamp_now)
            || usize::try_from(file.size).is_ok_and(|n| n > xmp::MAX_PACKET)
        {
            continue;
        }
        let Ok(bytes) = fs::read(root.join(&file.rel_path)) else {
            continue;
        };
        let hash = sidecar::hash_of(&bytes);
        let picture = root.join(sidecar::photo_of(&file.rel_path).unwrap_or_default());
        let updated = if hash_seen.as_deref() != Some(&hash) {
            let replace = hash_seen.is_some();
            let updated = apply(album, *id, &xmp::read(&bytes), replace)
                | apply_faces(album, *id, &bytes, &picture, replace);
            // What the album holds and the file does not is written next.
            album.sidecars().mark([*id]);
            updated
        } else if let Some(seen) = stamp_seen
            .as_deref()
            .filter(|s| !s.starts_with(xmp::READ_STAMP))
        {
            (!seen.starts_with(xmp::NAMES_STAMP) && apply_people(album, *id, &xmp::read(&bytes)))
                | apply_faces(album, *id, &bytes, &picture, false)
        } else {
            false
        };
        if updated {
            changed += 1;
        }
        stamps.push((*id, Some(stamp_now), Some(hash)));
    }
    stamp(album, SQL, stamps);
    changed
}

/// The read-back pass of a scan: sidecars the walk found, then the
/// pictures' own packets. Answers the photos whose info changed. Does
/// nothing in a view-only album.
pub fn after_scan(album: &Album, found: &[Listed], cancel: &AtomicBool) -> u32 {
    after_scan_counted(album, found, cancel, None)
}

/// [`after_scan`], reporting the pictures' own packets as the scan's
/// `read_back` stage on `progress` (#317): on a new album that is every
/// still, and it can take as long as a stage of the scan.
pub fn after_scan_counted(
    album: &Album,
    found: &[Listed],
    cancel: &AtomicBool,
    progress: Option<&crate::scan::progress::Progress>,
) -> u32 {
    if album.is_view_only() {
        return 0;
    }
    sidecars(album, found, cancel) + embedded(album, cancel, progress)
}

#[cfg(test)]
mod tests;
