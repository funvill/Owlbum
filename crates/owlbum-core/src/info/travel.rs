//! A photo's album info as XMP values: what an exported copy or a sidecar
//! file carries (docs/02-data.md, "Info that travels with the files",
//! issue 312).

use rusqlite::{Connection, OptionalExtension as _};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::album::Album;
use crate::info::fields::{self, Field, FieldSection};
use crate::info::locality::locality_at;
use crate::xmp::{Info, Prop};

/// Which album info is written, as the Save as dialog's checkboxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, from = "StoredAlbumInfo")]
pub struct AlbumInfo {
    /// Title, notes and the fields of the Notes section.
    pub typed: bool,
    /// The star, as a rating of 5 (its own choice since issue 313).
    pub star: bool,
    /// The place: its name, the fields of the Place section and the
    /// coordinates.
    pub place: bool,
    /// The names of the people in the photo.
    pub people: bool,
    /// The keywords and species the models found.
    pub keywords: bool,
    /// The text a describe model wrote.
    pub description: bool,
}

impl Default for AlbumInfo {
    fn default() -> Self {
        Self::ALL
    }
}

/// The choices as they are stored. Settings from before issue 313 have no
/// star of their own: it went with what was typed, so it follows that.
#[derive(Deserialize)]
#[serde(default)]
struct StoredAlbumInfo {
    typed: bool,
    star: Option<bool>,
    place: bool,
    people: bool,
    keywords: bool,
    description: bool,
}

impl Default for StoredAlbumInfo {
    fn default() -> Self {
        let all = AlbumInfo::ALL;
        Self {
            typed: all.typed,
            star: None,
            place: all.place,
            people: all.people,
            keywords: all.keywords,
            description: all.description,
        }
    }
}

impl From<StoredAlbumInfo> for AlbumInfo {
    fn from(s: StoredAlbumInfo) -> Self {
        Self {
            typed: s.typed,
            star: s.star.unwrap_or(s.typed),
            place: s.place,
            people: s.people,
            keywords: s.keywords,
            description: s.description,
        }
    }
}

impl AlbumInfo {
    pub const ALL: AlbumInfo = AlbumInfo {
        typed: true,
        star: true,
        place: true,
        people: true,
        keywords: true,
        description: true,
    };
    pub const NONE: AlbumInfo = AlbumInfo {
        typed: false,
        star: false,
        place: false,
        people: false,
        keywords: false,
        description: false,
    };

    /// True when nothing is written.
    pub fn is_none(self) -> bool {
        self == Self::NONE
    }

    /// The properties a changed copy must not carry because their part is
    /// unticked (issue 314): the file's own values of them are taken out,
    /// so a rating or a keyword another program wrote does not ride along
    /// in a copy that was asked to leave it out. The keywords stay out
    /// unless a field of the owner's writes some. The place is not here:
    /// what the file says about where it was taken follows "Metadata from
    /// the file". The creator and the copyright are the file's own.
    pub fn left_out(self) -> Vec<Prop> {
        let mut out = Vec::new();
        if !self.typed {
            out.extend([Prop::Title, Prop::Description, Prop::Headline, Prop::Fields]);
        }
        if !self.star {
            out.push(Prop::Rating);
        }
        if !self.people {
            out.push(Prop::People);
        }
        if !self.keywords {
            out.push(Prop::Subject);
        }
        if !self.description {
            out.push(Prop::AltText);
        }
        out
    }

    /// The same without the place, for "Remove location only".
    #[must_use]
    pub fn without_place(mut self) -> Self {
        self.place = false;
        self
    }
}

/// The XMP property a field's `property` names; None for `owlbum`, which
/// is written as a name and value pair.
pub fn prop_of(property: &str) -> Option<Prop> {
    Some(match property {
        "title" => Prop::Title,
        "description" => Prop::Description,
        "keywords" => Prop::Subject,
        "headline" => Prop::Headline,
        "creator" => Prop::Creator,
        "copyright" => Prop::Rights,
        "location" => Prop::Location,
        "city" => Prop::City,
        "state" => Prop::State,
        "country" => Prop::Country,
        _ => return None,
    })
}

/// The album's fields; the three built-in ones, all on, for an album from
/// before they were kept (version 7).
pub fn fields_of(conn: &Connection) -> Vec<Field> {
    if fields::in_schema(conn)
        && let Ok(list) = fields::load(conn)
    {
        return list;
    }
    fields::built_in()
}

/// The name a field is known by: the owner's, or the built-in field's id.
fn pair_name(f: &Field) -> String {
    if f.name.is_empty() {
        f.id.clone()
    } else {
        f.name.clone()
    }
}

/// Puts a field's values under its property. A text property that already
/// holds a value gets the next one after a blank line.
fn put(info: &mut Info, f: &Field, values: &[String]) {
    match prop_of(&f.property) {
        Some(p) if p.is_list() => {
            for v in values {
                info.add(p, v);
            }
        }
        Some(p) => {
            let joined = values.join(if f.kind.is_list() { ", " } else { "\n\n" });
            if joined.trim().is_empty() {
                return;
            }
            let held = info.props.entry(p).or_default();
            match held.first_mut() {
                Some(first) => {
                    first.push_str("\n\n");
                    first.push_str(joined.trim());
                }
                None => held.push(joined.trim().to_string()),
            }
        }
        None => {
            for v in values {
                if !v.trim().is_empty() {
                    info.fields.push((pair_name(f), v.trim().to_string()));
                }
            }
        }
    }
}

struct Row {
    star: bool,
    title: Option<String>,
    notes: Option<String>,
    place_name: Option<String>,
    place: Option<(f64, f64)>,
}

fn row(conn: &Connection, id: i64) -> Option<Row> {
    let title = if fields::in_schema(conn) {
        "title"
    } else {
        "NULL"
    };
    conn.query_row(
        &format!(
            "SELECT star, {title}, notes, loc_name, loc_lat, loc_lon, gps_lat, gps_lon
               FROM photos WHERE id = ?1"
        ),
        [id],
        |r| {
            let own: (Option<f64>, Option<f64>) = (r.get(4)?, r.get(5)?);
            let gps: (Option<f64>, Option<f64>) = (r.get(6)?, r.get(7)?);
            let pair = |p: (Option<f64>, Option<f64>)| p.0.zip(p.1);
            Ok(Row {
                star: r.get::<_, i64>(0)? != 0,
                title: r.get(1)?,
                notes: r.get(2)?,
                place_name: r.get(3)?,
                place: pair(own).or(pair(gps)),
            })
        },
    )
    .optional()
    .ok()
    .flatten()
}

fn strings(conn: &Connection, sql: &str, id: i64) -> Vec<String> {
    conn.prepare_cached(sql)
        .and_then(|mut st| {
            st.query_map([id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<String>>>()
        })
        .unwrap_or_default()
}

/// Photo `id`'s album info, the parts `what` names. A part the album's
/// database cannot give (an older album) is left out.
pub fn gather(conn: &Connection, id: i64, what: AlbumInfo) -> Info {
    let mut info = Info::default();
    let Some(row) = row(conn, id) else {
        return info;
    };
    let list = fields_of(conn);
    let own = fields::values(conn, id).unwrap_or_default();
    for f in list.iter().filter(|f| f.enabled) {
        // A field written as a place property is part of the place
        // whichever section it is shown in, so "Remove location only"
        // leaves it out.
        let placed = prop_of(&f.property).is_some_and(|p| Prop::PLACE.contains(&p));
        let wanted = match f.section {
            FieldSection::Place => what.place,
            FieldSection::Notes if placed => what.place,
            FieldSection::Notes => what.typed,
        };
        if !wanted {
            continue;
        }
        let values: Vec<String> = match f.id.as_str() {
            fields::TITLE => row.title.clone().into_iter().collect(),
            fields::NOTES => row.notes.clone().into_iter().collect(),
            fields::PLACE_NAME => row.place_name.clone().into_iter().collect(),
            other => own.get(other).cloned().unwrap_or_default(),
        };
        put(&mut info, f, &values);
    }
    if what.star && row.star {
        info.add(Prop::Rating, "5");
    }
    if what.place
        && let Some((lat, lon)) = row.place
        && lat.is_finite()
        && lon.is_finite()
    {
        info.set_gps(lat, lon);
    }
    if what.people {
        for name in strings(
            conn,
            "SELECT p.name FROM photo_people pp JOIN people p ON p.id = pp.person_id
              WHERE pp.photo_id = ?1 ORDER BY p.name COLLATE NOCASE",
            id,
        ) {
            info.add(Prop::People, &name);
        }
    }
    if what.keywords {
        // The colour keyword is the scan's, not a model's.
        for label in strings(
            conn,
            "SELECT DISTINCT label FROM photo_labels
              WHERE photo_id = ?1 AND kind = 'keyword' AND tagger <> 'colour' ORDER BY label",
            id,
        ) {
            info.add(Prop::Subject, &label);
        }
    }
    if what.description
        && let Some(text) = strings(
            conn,
            "SELECT description FROM tags
              WHERE photo_id = ?1 AND status = 'done' AND description IS NOT NULL
              ORDER BY made_at DESC LIMIT 1",
            id,
        )
        .first()
    {
        info.add(Prop::AltText, text);
    }
    info
}

/// Every property a sidecar of this album holds for Owlbum: the ones its
/// fields that are on are written as, and the ones that are not fields.
/// A property of a field that is off is left to whoever wrote it.
pub fn owned(conn: &Connection) -> Vec<Prop> {
    let mut out = vec![
        Prop::Rating,
        Prop::People,
        Prop::Subject,
        Prop::AltText,
        Prop::GpsLat,
        Prop::GpsLon,
        Prop::Fields,
    ];
    for f in fields_of(conn).iter().filter(|f| f.enabled) {
        if let Some(p) = prop_of(&f.property)
            && !out.contains(&p)
        {
            out.push(p);
        }
    }
    out
}

/// Photo `id`'s title, for a copy named from it (issue 313). None when it
/// has none, the Title field is turned off, or the album is older than
/// titles.
pub fn title_of(album: &Album, id: i64) -> Option<String> {
    album
        .db()
        .read(move |conn| {
            if !fields_of(conn)
                .iter()
                .any(|f| f.id == fields::TITLE && f.enabled)
            {
                return Ok(None);
            }
            Ok(conn
                .query_row("SELECT title FROM photos WHERE id = ?1", [id], |r| {
                    r.get::<_, Option<String>>(0)
                })
                .ok()
                .flatten())
        })
        .ok()
        .flatten()
        .filter(|t| !t.trim().is_empty())
}

/// [`gather`] read from the album; nothing when it cannot be read.
pub fn info_of(album: &Album, id: i64, what: AlbumInfo) -> Info {
    if what.is_none() {
        return Info::default();
    }
    album
        .db()
        .read(move |conn| Ok(gather(conn, id, what)))
        .unwrap_or_default()
}

/// What only a copy carries, added to [`gather`]'s (issue 314). A sidecar
/// of the album does not take these: the date and the names are not the
/// album's own words there.
///
/// - The date the owner typed, as `photoshop:DateCreated`, with what was
///   typed. It also goes into the EXIF block (issue 280), but a file with
///   no EXIF block has nowhere else to say when it was taken.
/// - The city, the state or province and the country of the place, looked
///   up in the bundled data ([`locality_at`]), each only when no field of
///   the owner's gave it. They go with the place, and are marked as
///   guesses ([`Info::soft`]): the file's own name for one stays.
fn for_copy(conn: &Connection, id: i64, what: AlbumInfo, info: &mut Info) {
    if what.typed
        && let Ok(Some(date)) = conn.query_row(
            "SELECT date_override FROM photos WHERE id = ?1",
            [id],
            |r| r.get::<_, Option<String>>(0),
        )
    {
        info.add(Prop::DateCreated, &date);
    }
    if what.place
        && let Some((lat, lon)) = info.gps()
    {
        let at = locality_at(lat, lon);
        for (prop, name) in [
            (Prop::City, at.city),
            (Prop::State, at.region),
            (Prop::Country, at.country),
        ] {
            if info.text(prop).is_none()
                && let Some(name) = name
            {
                info.add(prop, name);
                info.soft.push(prop);
            }
        }
    }
}

/// The info a copy of photo `id` carries: [`gather`]'s and [`for_copy`]'s;
/// nothing when it cannot be read.
pub fn copy_info_of(album: &Album, id: i64, what: AlbumInfo) -> Info {
    if what.is_none() {
        return Info::default();
    }
    album
        .db()
        .read(move |conn| {
            let mut info = gather(conn, id, what);
            for_copy(conn, id, what, &mut info);
            Ok(info)
        })
        .unwrap_or_default()
}

/// What the check before saving asks of photo `id` (issue 315): whether
/// it has a date, from its file or typed, and its size, upright. No date
/// and no size for a photo that is not there.
pub fn check_facts(album: &Album, id: i64) -> (bool, u32, u32) {
    album
        .db()
        .read(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT coalesce(date_override, captured_at) IS NOT NULL, width, height
                       FROM photos WHERE id = ?1",
                    [id],
                    |r| {
                        Ok((
                            r.get::<_, bool>(0)?,
                            r.get::<_, u32>(1)?,
                            r.get::<_, u32>(2)?,
                        ))
                    },
                )
                .unwrap_or((false, 0, 0)))
        })
        .unwrap_or((false, 0, 0))
}

/// The place set in the album for photo `id` (not the camera's), when
/// `what` carries the place.
pub fn place_of(album: &Album, id: i64, what: AlbumInfo) -> Option<(f64, f64)> {
    if !what.place {
        return None;
    }
    album
        .db()
        .read(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT loc_lat, loc_lon FROM photos WHERE id = ?1",
                    [id],
                    |r| Ok(r.get::<_, Option<f64>>(0)?.zip(r.get::<_, Option<f64>>(1)?)),
                )
                .optional()
                .ok()
                .flatten()
                .flatten())
        })
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests;
