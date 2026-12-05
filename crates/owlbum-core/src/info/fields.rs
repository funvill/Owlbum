//! Photo info fields (docs/02-data.md, "Photo info fields"; issue 311).
//!
//! The typed text fields of a photo are a list kept in the album: the
//! built-in Title, Notes and Place name, which can be turned off, and the
//! owner's own. `album_fields` reads the list and `album_fields_set`
//! replaces it. The values of the built-in fields are columns of `photos`;
//! the values of the owner's own are rows of `field_values`, written by
//! `photo_set_info` ([`super::typed`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::album::{Album, search, sqlite_error};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::text;

/// The most fields of the owner's own an album holds.
pub const MAX_FIELDS: usize = 30;
/// The longest name of a field, in characters.
pub const MAX_FIELD_NAME_CHARS: usize = 40;
/// The most choices a list field has.
pub const MAX_CHOICES: usize = 50;
/// The longest choice, in characters.
pub const MAX_CHOICE_CHARS: usize = 100;
/// The longest value of a one-line field, in characters.
pub const MAX_SHORT_CHARS: usize = 200;

/// The built-in fields' ids.
pub const TITLE: &str = "title";
pub const NOTES: &str = "notes";
pub const PLACE_NAME: &str = "place_name";
const BUILT_IN: [&str; 3] = [TITLE, NOTES, PLACE_NAME];

/// The metadata properties a field can be written to; `owlbum` is
/// Owlbum's own.
pub const PROPERTIES: [&str; 11] = [
    "owlbum",
    "title",
    "description",
    "keywords",
    "headline",
    "creator",
    "copyright",
    "location",
    "city",
    "state",
    "country",
];

/// What a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    /// One line of text.
    Short,
    /// Text of any length.
    Long,
    /// One of the field's choices.
    One,
    /// Any number of the field's choices.
    Many,
}

impl FieldKind {
    fn key(self) -> &'static str {
        match self {
            FieldKind::Short => "short",
            FieldKind::Long => "long",
            FieldKind::One => "one",
            FieldKind::Many => "many",
        }
    }

    fn of(key: &str) -> Self {
        match key {
            "long" => FieldKind::Long,
            "one" => FieldKind::One,
            "many" => FieldKind::Many,
            _ => FieldKind::Short,
        }
    }

    /// True for the kinds whose values come from the field's choices.
    pub fn is_list(self) -> bool {
        matches!(self, FieldKind::One | FieldKind::Many)
    }
}

/// The section of the details panel a field shows in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum FieldSection {
    Notes,
    Place,
}

impl FieldSection {
    fn key(self) -> &'static str {
        match self {
            FieldSection::Notes => "notes",
            FieldSection::Place => "place",
        }
    }

    fn of(key: &str) -> Self {
        if key == "place" {
            FieldSection::Place
        } else {
            FieldSection::Notes
        }
    }
}

/// One photo info field. The list's order is the order in settings and,
/// within a section, in the details panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Field {
    /// `title`, `notes` or `place_name` for the built-in fields; made by
    /// Owlbum for the owner's own. Empty in `album_fields_set` for a field
    /// to add.
    pub id: String,
    /// Empty for a built-in field: the program's own words name it.
    pub name: String,
    pub kind: FieldKind,
    pub section: FieldSection,
    /// A field that is off is not shown, searched or exported; its values
    /// are kept.
    pub enabled: bool,
    /// One of [`PROPERTIES`].
    pub property: String,
    /// The choices of a list field, in the owner's order; empty otherwise.
    pub choices: Vec<String>,
    /// True for Title, Notes and Place name.
    #[serde(default)]
    pub builtin: bool,
    /// How many photos that are not missing have a value. Read only.
    #[serde(default)]
    pub used: u32,
}

/// `album_fields_set`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FieldsChanged {
    pub fields: Vec<Field>,
    /// The album's revision after the change.
    pub revision: u64,
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::InvalidField, message)
}

/// A name or choice: trimmed, inner runs of white space made one space.
fn clean(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What `photo_set_info` needs to know of a field of the owner's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    pub kind: FieldKind,
    pub choices: Vec<String>,
}

fn choices_of(json: &str) -> Vec<String> {
    serde_json::from_str(json).unwrap_or_default()
}

/// The album's fields in order, without their counts.
pub fn load(conn: &Connection) -> rusqlite::Result<Vec<Field>> {
    let mut st = conn.prepare_cached(
        "SELECT id, name, kind, section, enabled, property, choices FROM fields
          ORDER BY position, id",
    )?;
    st.query_map([], |r| {
        let id: String = r.get(0)?;
        Ok(Field {
            builtin: BUILT_IN.contains(&id.as_str()),
            id,
            name: r.get(1)?,
            kind: FieldKind::of(&r.get::<_, String>(2)?),
            section: FieldSection::of(&r.get::<_, String>(3)?),
            enabled: r.get::<_, i64>(4)? != 0,
            property: r.get(5)?,
            choices: choices_of(&r.get::<_, String>(6)?),
            used: 0,
        })
    })?
    .collect()
}

/// The fields of the owner's own by id, for checking typed values.
pub fn shapes(tx: &Transaction<'_>) -> rusqlite::Result<HashMap<String, Shape>> {
    Ok(load(tx)?
        .into_iter()
        .filter(|f| !f.builtin)
        .map(|f| {
            (
                f.id,
                Shape {
                    kind: f.kind,
                    choices: f.choices,
                },
            )
        })
        .collect())
}

/// True when the album's database has photo info fields: false for an
/// album from before version 7 that is read view-only, which then shows
/// the built-in fields, all on, and has no title.
pub fn in_schema(conn: &Connection) -> bool {
    conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .is_ok_and(|v| v >= 7)
}

/// The built-in fields, all on: what an album from before fields has.
pub fn built_in() -> Vec<Field> {
    let field = |id: &str, kind, section, property: &str| Field {
        id: id.to_owned(),
        name: String::new(),
        kind,
        section,
        enabled: true,
        property: property.to_owned(),
        choices: Vec::new(),
        builtin: true,
        used: 0,
    };
    vec![
        field(TITLE, FieldKind::Short, FieldSection::Notes, "title"),
        field(NOTES, FieldKind::Long, FieldSection::Notes, "description"),
        field(
            PLACE_NAME,
            FieldKind::Short,
            FieldSection::Place,
            "location",
        ),
    ]
}

/// What deleting fields took away, so `album_undo` can put it back
/// (docs/05-organising.md, "What can be undone").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldStep {
    pub label: &'static str,
    /// Each deleted field with its place in the list.
    pub fields: Vec<(Field, i64)>,
    /// Their values: photo, field, order, value.
    pub values: Vec<(i64, String, i64, String)>,
}

impl FieldStep {
    /// The photos that had a value, once each.
    pub fn ids(&self) -> Vec<i64> {
        let mut ids: Vec<i64> = self.values.iter().map(|v| v.0).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

/// Puts back the fields `step` holds, with their values on the photos that
/// still have a row, and answers those photos. A field whose name another
/// field has taken since is left out with its values. Records no undo
/// step and does not raise the revision; the caller does.
pub fn restore_fields(album: &Album, step: &FieldStep) -> AppResult<Vec<i64>> {
    let step = step.clone();
    let back = restore_fields_in(album, step);
    if back.is_ok() {
        crate::sidecar::mark_all(album);
    }
    back
}

fn restore_fields_in(album: &Album, step: FieldStep) -> AppResult<Vec<i64>> {
    album.write_photos(move |tx, _| {
        let failed = sqlite_error(text::album::WRITING_DATABASE);
        let now = load(tx).map_err(&failed)?;
        let mut back: HashSet<String> = HashSet::new();
        for (f, position) in &step.fields {
            let taken = now
                .iter()
                .any(|n| n.id == f.id || n.name.to_lowercase() == f.name.to_lowercase());
            if taken {
                continue;
            }
            tx.execute(
                "INSERT INTO fields (id, name, kind, section, position, enabled, property, choices)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    f.id,
                    f.name,
                    f.kind.key(),
                    f.section.key(),
                    position,
                    f.enabled,
                    f.property,
                    serde_json::to_string(&f.choices).unwrap_or_else(|_| "[]".into())
                ],
            )
            .map_err(&failed)?;
            back.insert(f.id.clone());
        }
        let mut done: HashSet<i64> = HashSet::new();
        for (photo, field, ord, value) in &step.values {
            if !back.contains(field) {
                continue;
            }
            let n = tx
                .execute(
                    "INSERT INTO field_values (photo_id, field_id, ord, value)
                     SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM photos WHERE id = ?1)",
                    params![photo, field, ord, value],
                )
                .map_err(&failed)?;
            if n > 0 {
                done.insert(*photo);
            }
        }
        for id in &done {
            search::reindex(tx, *id)?;
        }
        let mut done: Vec<i64> = done.into_iter().collect();
        done.sort_unstable();
        Ok(done)
    })
}

/// `album_fields()`: the album's fields in order, each with the number of
/// photos that have a value.
pub fn album_fields(album: &Album) -> AppResult<Vec<Field>> {
    album.db().read(|conn| {
        let failed = sqlite_error(text::photo::READING_DETAIL);
        if !in_schema(conn) {
            return Ok(built_in());
        }
        let mut fields = load(conn).map_err(&failed)?;
        let mut used: HashMap<String, u32> = HashMap::new();
        let mut st = conn
            .prepare(
                "SELECT v.field_id, count(DISTINCT v.photo_id) FROM field_values v
                   JOIN photos p ON p.id = v.photo_id WHERE p.missing = 0 GROUP BY v.field_id",
            )
            .map_err(&failed)?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))
            .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
            .map_err(&failed)?;
        used.extend(rows);
        let (title, notes, place): (u32, u32, u32) = conn
            .query_row(
                "SELECT count(title), count(notes), count(loc_name) FROM photos WHERE missing = 0",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(&failed)?;
        used.extend([
            (TITLE.to_owned(), title),
            (NOTES.to_owned(), notes),
            (PLACE_NAME.to_owned(), place),
        ]);
        for f in &mut fields {
            f.used = used.get(&f.id).copied().unwrap_or(0);
        }
        Ok(fields)
    })
}

/// The names a field of the owner's own cannot have, in lower case: the
/// built-in fields' names and the search box's known keys, so a field's
/// name can be a query word (docs/05-organising.md, "Known keys").
fn reserved(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["title", "notes", "place", "place name", "field"].contains(&lower.as_str())
        || crate::query::parse::KEYS.contains(&lower.as_str())
}

/// The cleaned choices of a list field.
fn checked_choices(kind: FieldKind, choices: &[String]) -> AppResult<Vec<String>> {
    if !kind.is_list() {
        return Ok(Vec::new());
    }
    let mut seen = HashSet::new();
    let out: Vec<String> = choices
        .iter()
        .map(|c| clean(c))
        .filter(|c| !c.is_empty() && seen.insert(c.to_lowercase()))
        .collect();
    if out.is_empty() {
        return Err(invalid(text::fields::NO_CHOICES));
    }
    if out.len() > MAX_CHOICES {
        return Err(invalid(text::fields::too_many_choices(MAX_CHOICES)));
    }
    if out.iter().any(|c| c.chars().count() > MAX_CHOICE_CHARS) {
        return Err(invalid(text::fields::choice_too_long(MAX_CHOICE_CHARS)));
    }
    Ok(out)
}

/// Checks `list` against the fields the album has (`now`) and answers the
/// list to store: built-in fields keep everything but their place in the
/// list and whether they are on; a new field gets an id.
fn checked(now: &[Field], list: Vec<Field>) -> AppResult<Vec<Field>> {
    let by_id: HashMap<&str, &Field> = now.iter().map(|f| (f.id.as_str(), f)).collect();
    let mut seen_ids = HashSet::new();
    let mut names = HashSet::new();
    let mut out = Vec::with_capacity(list.len());
    for f in list {
        if !f.id.is_empty() && !seen_ids.insert(f.id.clone()) {
            return Err(invalid(text::fields::UNKNOWN));
        }
        if BUILT_IN.contains(&f.id.as_str()) {
            let Some(stored) = by_id.get(f.id.as_str()) else {
                return Err(invalid(text::fields::UNKNOWN));
            };
            out.push(Field {
                enabled: f.enabled,
                used: 0,
                ..(*stored).clone()
            });
            continue;
        }
        let name = clean(&f.name);
        if name.is_empty() {
            return Err(invalid(text::fields::NO_NAME));
        }
        if name.chars().count() > MAX_FIELD_NAME_CHARS {
            return Err(invalid(text::fields::name_too_long(MAX_FIELD_NAME_CHARS)));
        }
        // A name is a key in the search box, where `:` and `"` have a meaning.
        if name.contains([':', '"']) || name.chars().any(char::is_control) {
            return Err(invalid(text::fields::NAME_CHARACTERS));
        }
        if reserved(&name) {
            return Err(invalid(text::fields::name_taken(&name)));
        }
        if !names.insert(name.to_lowercase()) {
            return Err(invalid(text::fields::name_twice(&name)));
        }
        if !PROPERTIES.contains(&f.property.as_str()) {
            return Err(invalid(text::fields::UNKNOWN));
        }
        let (id, kind) = if f.id.is_empty() {
            let id = format!("f-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
            (id, f.kind)
        } else {
            // A field's kind is set when it is made.
            match by_id.get(f.id.as_str()) {
                Some(stored) if stored.kind == f.kind => (f.id, f.kind),
                _ => return Err(invalid(text::fields::UNKNOWN)),
            }
        };
        out.push(Field {
            id,
            name,
            kind,
            section: f.section,
            enabled: f.enabled,
            property: f.property,
            choices: checked_choices(kind, &f.choices)?,
            builtin: false,
            used: 0,
        });
    }
    if BUILT_IN
        .iter()
        .any(|b| !out.iter().any(|f| f.id.as_str() == *b))
    {
        return Err(invalid(text::fields::UNKNOWN));
    }
    if out.iter().filter(|f| !f.builtin).count() > MAX_FIELDS {
        return Err(invalid(text::fields::too_many(MAX_FIELDS)));
    }
    Ok(out)
}

/// The photos whose search text holds a value of field `id`.
fn holders(tx: &Transaction<'_>, id: &str) -> rusqlite::Result<Vec<i64>> {
    let sql = match id {
        TITLE => "SELECT id FROM photos WHERE title IS NOT NULL AND ?1 = ?1",
        NOTES => "SELECT id FROM photos WHERE notes IS NOT NULL AND ?1 = ?1",
        PLACE_NAME => "SELECT id FROM photos WHERE loc_name IS NOT NULL AND ?1 = ?1",
        _ => "SELECT DISTINCT photo_id FROM field_values WHERE field_id = ?1",
    };
    tx.prepare(sql)?.query_map([id], |r| r.get(0))?.collect()
}

/// `album_fields_set(fields)`: replaces the album's list of fields. A
/// field of the owner's own that the list lacks is deleted with its
/// values; that is one undo step, labelled `delete field`. The search text
/// of every photo that held a value of a field
/// deleted, turned on or turned off is written again. `view_only` in a
/// view-only album; `invalid_field` when the list breaks a rule; each
/// writes nothing. The revision is raised; the caller sends
/// `album_changed` with reason `info`.
pub fn set_fields(album: &Album, list: Vec<Field>) -> AppResult<FieldsChanged> {
    if album.is_view_only() {
        return Err(AppError::new(ErrorCode::ViewOnly, text::photo::VIEW_ONLY));
    }
    let step = album.write_photos(move |tx, _| {
        let failed = sqlite_error(text::album::WRITING_DATABASE);
        let now = load(tx).map_err(&failed)?;
        let next = checked(&now, list)?;
        let mut step = FieldStep {
            label: "delete field",
            fields: Vec::new(),
            values: Vec::new(),
        };
        let was: BTreeMap<&str, bool> = now.iter().map(|f| (f.id.as_str(), f.enabled)).collect();
        // Photos to index again, read while the old values are still there.
        let mut stale: HashSet<i64> = HashSet::new();
        for f in &now {
            let after = next.iter().find(|n| n.id == f.id).map(|n| n.enabled);
            if after != Some(f.enabled) {
                stale.extend(holders(tx, &f.id).map_err(&failed)?);
            }
        }
        for f in &now {
            if !next.iter().any(|n| n.id == f.id) {
                let position: i64 = tx
                    .query_row("SELECT position FROM fields WHERE id = ?1", [&f.id], |r| {
                        r.get(0)
                    })
                    .map_err(&failed)?;
                step.fields.push((f.clone(), position));
                let mut st = tx
                    .prepare(
                        "SELECT photo_id, field_id, ord, value FROM field_values
                          WHERE field_id = ?1 ORDER BY photo_id, ord",
                    )
                    .map_err(&failed)?;
                let rows = st
                    .query_map([&f.id], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                    })
                    .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
                    .map_err(&failed)?;
                step.values.extend(rows);
                tx.execute("DELETE FROM field_values WHERE field_id = ?1", [&f.id])
                    .map_err(&failed)?;
                tx.execute("DELETE FROM fields WHERE id = ?1", [&f.id])
                    .map_err(&failed)?;
            }
        }
        for (position, f) in next.iter().enumerate() {
            let choices = serde_json::to_string(&f.choices).unwrap_or_else(|_| "[]".into());
            if was.contains_key(f.id.as_str()) {
                tx.execute(
                    "UPDATE fields SET name = ?2, section = ?3, position = ?4, enabled = ?5,
                            property = ?6, choices = ?7 WHERE id = ?1",
                    params![
                        f.id,
                        if f.builtin { "" } else { f.name.as_str() },
                        f.section.key(),
                        position as i64,
                        f.enabled,
                        f.property,
                        choices
                    ],
                )
                .map_err(&failed)?;
            } else {
                tx.execute(
                    "INSERT INTO fields (id, name, kind, section, position, enabled, property, choices)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        f.id,
                        f.name,
                        f.kind.key(),
                        f.section.key(),
                        position as i64,
                        f.enabled,
                        f.property,
                        choices
                    ],
                )
                .map_err(&failed)?;
            }
        }
        for id in stale {
            search::reindex(tx, id)?;
        }
        Ok(step)
    })?;
    if !step.fields.is_empty() {
        album.undo().push(crate::album::undo::Step::Fields(step));
    }
    crate::sidecar::mark_all(album);
    let revision = album.next_revision();
    Ok(FieldsChanged {
        fields: album_fields(album)?,
        revision,
    })
}

/// A one-line value: line ends made spaces, trimmed; None when nothing is
/// left. `invalid_field` when it is longer than [`MAX_SHORT_CHARS`].
pub fn clean_short(value: Option<String>) -> AppResult<Option<String>> {
    let Some(v) = value else { return Ok(None) };
    let v = clean(&v);
    if v.chars().count() > MAX_SHORT_CHARS {
        return Err(invalid(text::fields::value_too_long(MAX_SHORT_CHARS)));
    }
    Ok((!v.is_empty()).then_some(v))
}

/// The values to store for a field of shape `shape`, from what was sent.
/// `held` is what the photo has now: a choice since taken off the list may
/// stay on a photo that has it.
pub fn checked_values(shape: &Shape, sent: &[String], held: &[String]) -> AppResult<Vec<String>> {
    match shape.kind {
        FieldKind::Short => Ok(clean_short(sent.first().cloned())?.into_iter().collect()),
        FieldKind::Long => Ok(sent
            .first()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .into_iter()
            .collect()),
        FieldKind::One | FieldKind::Many => {
            let mut out: Vec<String> = Vec::new();
            for v in sent {
                let Some(known) = shape.choices.iter().chain(held).find(|c| *c == v) else {
                    return Err(invalid(text::fields::not_a_choice(v)));
                };
                if !out.contains(known) {
                    out.push(known.clone());
                }
            }
            if shape.kind == FieldKind::One {
                out.truncate(1);
            }
            Ok(out)
        }
    }
}

/// Photo `id`'s values of the owner's own fields, by field id; a field
/// with no value is left out.
pub fn values(conn: &Connection, id: i64) -> rusqlite::Result<BTreeMap<String, Vec<String>>> {
    if !in_schema(conn) {
        return Ok(BTreeMap::new());
    }
    let mut st = conn.prepare_cached(
        "SELECT field_id, value FROM field_values WHERE photo_id = ?1 ORDER BY field_id, ord",
    )?;
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in st.query_map([id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (field, value) = row?;
        out.entry(field).or_default().push(value);
    }
    Ok(out)
}

/// Writes photo `id`'s values of field `field`, replacing what it had.
pub fn write_values(
    tx: &Transaction<'_>,
    id: i64,
    field: &str,
    values: &[String],
) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM field_values WHERE photo_id = ?1 AND field_id = ?2",
        params![id, field],
    )?;
    for (ord, value) in values.iter().enumerate() {
        tx.execute(
            "INSERT INTO field_values (photo_id, field_id, ord, value) VALUES (?1, ?2, ?3, ?4)",
            params![id, field, ord as i64, value],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
