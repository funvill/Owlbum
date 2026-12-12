use std::path::Path;
use std::sync::Mutex;

use serde_json::json;

use super::*;
use crate::album::{Album, OpenOptions};
use crate::info::detail::photo_detail;
use crate::info::typed::{InfoPatch, restore_info, set_info, set_info_step};
use crate::scan::memory::Overlay;

fn album(dir: &Path) -> Album {
    Album::open(dir, &OpenOptions::default()).unwrap()
}

fn photo(album: &Album, name: &str) -> i64 {
    let name = name.to_owned();
    album
        .write_photos(move |tx, touched| {
            tx.execute(
                "INSERT INTO photos (rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                     kind, format, width, height, scan_version)
                 VALUES (?1, '', ?1, 1, 1, 'fk', 'tk', 'image', 'jpeg', 10, 10, 1)",
                [&name],
            )
            .unwrap();
            let id = tx.last_insert_rowid();
            touched.photo(id);
            Ok(id)
        })
        .unwrap()
}

fn patch(v: serde_json::Value) -> InfoPatch {
    serde_json::from_value(v).unwrap()
}

fn hits(album: &Album, q: &'static str) -> i64 {
    album
        .db()
        .read(move |conn| {
            Ok(conn
                .query_row(
                    "SELECT count(*) FROM search WHERE search MATCH ?1",
                    [q],
                    |r| r.get(0),
                )
                .unwrap())
        })
        .unwrap()
}

/// A field to add.
fn new(name: &str, kind: FieldKind, choices: &[&str]) -> Field {
    Field {
        id: String::new(),
        name: name.to_owned(),
        kind,
        section: FieldSection::Notes,
        enabled: true,
        property: "owlbum".to_owned(),
        choices: choices.iter().map(|c| (*c).to_owned()).collect(),
        builtin: false,
        used: 0,
    }
}

/// Adds `field` at the end of the album's list and answers its id.
fn add(album: &Album, field: Field) -> String {
    let mut list = album_fields(album).unwrap();
    list.push(field);
    let changed = set_fields(album, list).unwrap();
    changed.fields.last().unwrap().id.clone()
}

#[test]
fn a_new_album_has_title_notes_and_place_name_all_on() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let fields = album_fields(&album).unwrap();
    let ids: Vec<&str> = fields.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, [TITLE, NOTES, PLACE_NAME]);
    assert!(
        fields
            .iter()
            .all(|f| f.builtin && f.enabled && f.name.is_empty())
    );
    assert_eq!(fields[0].kind, FieldKind::Short);
    assert_eq!(fields[0].section, FieldSection::Notes);
    assert_eq!(fields[0].property, "title");
    assert_eq!(fields[2].section, FieldSection::Place);
}

#[test]
fn the_title_is_one_line_saved_searched_and_undone() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    let (_, step) = set_info_step(
        &album,
        vec![id],
        patch(json!({ "title": "  Great blue\n heron " })),
    )
    .unwrap();
    let step = step.unwrap();
    assert_eq!(step.label, "title");
    let d = photo_detail(&album, &Mutex::new(Overlay::default()), id).unwrap();
    assert_eq!(d.title.as_deref(), Some("Great blue heron"));
    assert_eq!(hits(&album, "title:heron"), 1);
    assert_eq!(album_fields(&album).unwrap()[0].used, 1);

    restore_info(&album, &step).unwrap();
    let d = photo_detail(&album, &Mutex::new(Overlay::default()), id).unwrap();
    assert_eq!(d.title, None);
    assert_eq!(hits(&album, "heron"), 0);

    let long = "x".repeat(MAX_SHORT_CHARS + 1);
    let err = set_info(&album, vec![id], patch(json!({ "title": long }))).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidField);
}

#[test]
fn a_field_of_your_own_is_added_set_searched_and_undone() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    let text = add(
        &album,
        new("  Story  behind ", FieldKind::Long, &["ignored"]),
    );
    let many = add(
        &album,
        new("Category", FieldKind::Many, &["birds", "Birds", " sky "]),
    );
    let list = album_fields(&album).unwrap();
    assert_eq!(list[3].name, "Story behind");
    assert!(list[3].choices.is_empty());
    assert_eq!(list[4].choices, ["birds", "sky"]);
    assert!(text.starts_with("f-") && text.len() == 10);

    let (_, step) = set_info_step(
        &album,
        vec![id],
        patch(json!({ "fields": { &text: ["  at dusk "], &many: ["sky", "birds", "sky"] } })),
    )
    .unwrap();
    let step = step.unwrap();
    assert_eq!(step.label, "field");
    let d = photo_detail(&album, &Mutex::new(Overlay::default()), id).unwrap();
    assert_eq!(d.fields[&text], ["at dusk"]);
    assert_eq!(d.fields[&many], ["sky", "birds"]);
    assert_eq!(hits(&album, "fields:dusk"), 1);
    assert_eq!(hits(&album, "birds"), 1);
    assert_eq!(album_fields(&album).unwrap()[4].used, 1);

    // The same values again change nothing.
    let again = set_info(
        &album,
        vec![id],
        patch(json!({ "fields": { &many: ["sky", "birds"] } })),
    )
    .unwrap();
    assert!(again.changed.is_empty());

    // An empty list clears; undo brings both back.
    set_info(&album, vec![id], patch(json!({ "fields": { &many: [] } }))).unwrap();
    let d = photo_detail(&album, &Mutex::new(Overlay::default()), id).unwrap();
    assert!(!d.fields.contains_key(&many));
    restore_info(&album, &step).unwrap();
    let d = photo_detail(&album, &Mutex::new(Overlay::default()), id).unwrap();
    assert!(d.fields.is_empty());
    assert_eq!(hits(&album, "dusk"), 0);
}

#[test]
fn a_value_must_be_a_choice_unless_the_photo_already_has_it() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    let one = add(&album, new("Season", FieldKind::One, &["spring", "autumn"]));
    let set =
        |v: serde_json::Value| set_info(&album, vec![id], patch(json!({ "fields": { &one: v } })));
    assert_eq!(
        set(json!(["winter"])).unwrap_err().code,
        ErrorCode::InvalidField
    );
    set(json!(["autumn", "spring"])).unwrap();
    let d = photo_detail(&album, &Mutex::new(Overlay::default()), id).unwrap();
    assert_eq!(d.fields[&one], ["autumn"]);

    // "autumn" leaves the list; the photo keeps it and may send it again.
    let mut list = album_fields(&album).unwrap();
    list[3].choices = vec!["spring".into()];
    set_fields(&album, list).unwrap();
    let d = photo_detail(&album, &Mutex::new(Overlay::default()), id).unwrap();
    assert_eq!(d.fields[&one], ["autumn"]);
    assert!(set(json!(["autumn"])).unwrap().changed.is_empty());

    let err = set_info(
        &album,
        vec![id],
        patch(json!({ "fields": { "f-nosuch00": ["x"] } })),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidField);
}

#[test]
fn turning_a_field_off_keeps_its_values_and_takes_them_out_of_search() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    let story = add(&album, new("Story", FieldKind::Short, &[]));
    set_info(
        &album,
        vec![id],
        patch(json!({ "title": "Heron", "notes": "misty", "fields": { &story: ["dusk"] } })),
    )
    .unwrap();
    let mut list = album_fields(&album).unwrap();
    for f in &mut list {
        f.enabled = false;
    }
    let before = album.revision();
    let changed = set_fields(&album, list.clone()).unwrap();
    assert!(changed.revision > before);
    assert_eq!(
        (
            hits(&album, "heron"),
            hits(&album, "misty"),
            hits(&album, "dusk")
        ),
        (0, 0, 0)
    );
    let d = photo_detail(&album, &Mutex::new(Overlay::default()), id).unwrap();
    assert_eq!(d.title.as_deref(), Some("Heron"));
    assert_eq!(d.fields[&story], ["dusk"]);

    for f in &mut list {
        f.enabled = true;
    }
    set_fields(&album, list).unwrap();
    assert_eq!(
        (
            hits(&album, "heron"),
            hits(&album, "misty"),
            hits(&album, "dusk")
        ),
        (1, 1, 1)
    );
}

#[test]
fn deleting_a_field_deletes_its_values_and_the_order_is_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    let story = add(&album, new("Story", FieldKind::Short, &[]));
    let (_, step) = set_info_step(
        &album,
        vec![id],
        patch(json!({ "fields": { &story: ["dusk"] } })),
    )
    .unwrap();
    let mut list = album_fields(&album).unwrap();
    list.retain(|f| f.id != story);
    list.reverse();
    let changed = set_fields(&album, list).unwrap();
    let ids: Vec<&str> = changed.fields.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, [PLACE_NAME, NOTES, TITLE]);
    assert_eq!(hits(&album, "dusk"), 0);
    let d = photo_detail(&album, &Mutex::new(Overlay::default()), id).unwrap();
    assert!(d.fields.is_empty());
    // Undoing the value of a field that is gone writes nothing and does not fail.
    restore_info(&album, &step.unwrap()).unwrap();
}

#[test]
fn a_list_that_breaks_a_rule_is_refused_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let base = album_fields(&album).unwrap();
    let with = |f: Field| {
        let mut l = base.clone();
        l.push(f);
        set_fields(&album, l).map(|_| ()).map_err(|e| e.code)
    };
    let bad = Err(ErrorCode::InvalidField);
    assert_eq!(with(new("  ", FieldKind::Short, &[])), bad);
    assert_eq!(with(new(&"n".repeat(41), FieldKind::Short, &[])), bad);
    for taken in [
        "Title",
        "notes",
        "Place",
        "tag",
        "HAS",
        "field",
        "a:b",
        "say \"x\"",
    ] {
        assert_eq!(with(new(taken, FieldKind::Short, &[])), bad, "{taken}");
    }
    assert_eq!(with(new("Season", FieldKind::One, &[" "])), bad);
    let many: Vec<String> = (0..51).map(|i| format!("c{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(with(new("Season", FieldKind::Many, &many)), bad);
    let mut odd = new("Odd", FieldKind::Short, &[]);
    odd.property = "nonsense".into();
    assert_eq!(with(odd), bad);

    // Two of one name, a built-in left out, an id the album lacks, a changed kind.
    let mut l = base.clone();
    l.extend([
        new("Story", FieldKind::Short, &[]),
        new("story", FieldKind::Long, &[]),
    ]);
    assert_eq!(
        set_fields(&album, l).unwrap_err().code,
        ErrorCode::InvalidField
    );
    assert_eq!(
        set_fields(&album, base[1..].to_vec()).unwrap_err().code,
        ErrorCode::InvalidField
    );
    let mut ghost = new("Ghost", FieldKind::Short, &[]);
    ghost.id = "f-00000000".into();
    assert_eq!(with(ghost), bad);
    let story = add(&album, new("Story", FieldKind::Short, &[]));
    let mut l = album_fields(&album).unwrap();
    l.iter_mut().find(|f| f.id == story).unwrap().kind = FieldKind::Long;
    assert_eq!(
        set_fields(&album, l).unwrap_err().code,
        ErrorCode::InvalidField
    );

    // More than 30 of your own.
    let mut l = album_fields(&album).unwrap();
    l.extend((0..30).map(|i| new(&format!("Extra {i}"), FieldKind::Short, &[])));
    assert_eq!(
        set_fields(&album, l).unwrap_err().code,
        ErrorCode::InvalidField
    );
    assert_eq!(album_fields(&album).unwrap().len(), 4);
}

#[test]
fn a_built_in_field_keeps_its_name_kind_and_property() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let mut list = album_fields(&album).unwrap();
    list[0].name = "Heading".into();
    list[0].kind = FieldKind::Long;
    list[0].property = "copyright".into();
    list[0].enabled = false;
    let changed = set_fields(&album, list).unwrap();
    let title = &changed.fields[0];
    assert_eq!(
        (title.name.as_str(), title.kind, title.property.as_str()),
        ("", FieldKind::Short, "title")
    );
    assert!(!title.enabled);
}

#[test]
fn an_album_from_before_fields_gains_them_and_keeps_its_search_text() {
    use crate::album::schema::{MIGRATIONS, migrate};
    let mut conn = rusqlite::Connection::open_in_memory().unwrap();
    for m in MIGRATIONS.iter().filter(|m| m.version <= 6) {
        conn.execute_batch(m.sql).unwrap();
    }
    conn.pragma_update(None, "user_version", 6).unwrap();
    conn.execute_batch(
        "INSERT INTO photos (id, rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                             kind, format, width, height, scan_version, notes, loc_name)
         VALUES (1, 'beach.jpg', '', 'beach.jpg', 1, 1, 'k', 't', 'image', 'jpeg', 1, 1, 1,
                 'sunny day', 'Nice');
         INSERT INTO people (id, name) VALUES (1, 'Ann');
         INSERT INTO photo_people VALUES (1, 1);
         INSERT INTO photo_labels (kind, label, photo_id, tagger) VALUES ('keyword', 'dog', 1, 'keywords');
         INSERT INTO search (rowid, file_name, notes) VALUES (1, 'beach.jpg', 'sunny day');",
    )
    .unwrap();
    migrate(&mut conn).unwrap();
    assert_eq!(load(&conn).unwrap().len(), 3);
    for q in [
        "file_name:beach",
        "notes:sunny",
        "people:ann",
        "place:nice",
        "keywords:dog",
    ] {
        let n: i64 = conn
            .query_row(
                "SELECT count(*) FROM search WHERE search MATCH ?1",
                [q],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "{q}");
    }
}

#[test]
fn deleting_a_field_is_one_undo_step_that_brings_it_and_its_values_back() {
    use crate::album::undo::{UndoOutcome, undo};
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    let story = add(&album, new("Story", FieldKind::Short, &[]));
    let cat = add(&album, new("Category", FieldKind::Many, &["birds", "sky"]));
    set_info(
        &album,
        vec![id],
        patch(json!({ "fields": { &story: ["dusk"], &cat: ["sky", "birds"] } })),
    )
    .unwrap();
    let before = album_fields(&album).unwrap();
    let mut list = before.clone();
    list.retain(|f| f.id != cat);
    set_fields(&album, list).unwrap();
    assert_eq!(hits(&album, "birds"), 0);

    let undone = undo(&album).unwrap();
    assert_eq!(undone.outcome, UndoOutcome::Done);
    assert_eq!(undone.label.as_deref(), Some("delete field"));
    assert_eq!(undone.ids, [id]);
    assert_eq!(album_fields(&album).unwrap(), before);
    let d = photo_detail(&album, &Mutex::new(Overlay::default()), id).unwrap();
    assert_eq!(d.fields[&cat], ["sky", "birds"]);
    assert_eq!(hits(&album, "birds"), 1);

    // A field no photo used comes back too, and the revision moves.
    let empty = add(&album, new("Empty", FieldKind::Short, &[]));
    let mut list = album_fields(&album).unwrap();
    list.retain(|f| f.id != empty);
    set_fields(&album, list).unwrap();
    let revision = album.revision();
    let undone = undo(&album).unwrap();
    assert_eq!(undone.outcome, UndoOutcome::Done);
    assert!(undone.ids.is_empty() && undone.revision > revision);
    assert!(album_fields(&album).unwrap().iter().any(|f| f.id == empty));

    // A field whose name was taken since stays deleted.
    let mut list = album_fields(&album).unwrap();
    list.retain(|f| f.id != story);
    set_fields(&album, list).unwrap();
    let step = album.undo().pop().unwrap();
    add(&album, new("story", FieldKind::Long, &[]));
    album.undo().push(step);
    let undone = undo(&album).unwrap();
    assert_eq!(undone.outcome, UndoOutcome::Gone);
    assert!(!album_fields(&album).unwrap().iter().any(|f| f.id == story));
}

#[test]
fn an_older_album_read_view_only_shows_the_built_in_fields_and_no_title() {
    use crate::organise::tidy;
    let tmp = tempfile::tempdir().unwrap();
    let (id, shown) = {
        let album = album(tmp.path());
        let id = photo(&album, "a.jpg");
        let shown = photo(&album, "b.jpg");
        set_info(&album, vec![id, shown], patch(json!({ "notes": "misty" }))).unwrap();
        album
            .write_photos(move |tx, touched| {
                tx.execute("UPDATE photos SET missing = 1 WHERE id = ?1", [id])
                    .unwrap();
                touched.photo(id);
                Ok(())
            })
            .unwrap();
        (id, shown)
    };
    // As version 6 left it.
    let db = tmp.path().join(".owlbum").join("owlbum.sqlite");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(
        "DROP TABLE field_values; DROP TABLE fields; ALTER TABLE photos DROP COLUMN title;
         PRAGMA user_version = 6;",
    )
    .unwrap();
    drop(conn);

    let old = Album::open(
        tmp.path(),
        &OpenOptions {
            view_only: true,
            ..OpenOptions::default()
        },
    )
    .unwrap();
    assert!(old.is_view_only());
    let fields = album_fields(&old).unwrap();
    let ids: Vec<&str> = fields.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, [TITLE, NOTES, PLACE_NAME]);
    assert!(fields.iter().all(|f| f.enabled && f.builtin));
    let d = photo_detail(&old, &Mutex::new(Overlay::default()), shown).unwrap();
    assert_eq!(
        (d.notes.as_deref(), d.title, d.fields.len()),
        (Some("misty"), None, 0)
    );
    let conn = rusqlite::Connection::open(&db).unwrap();
    assert!(!in_schema(&conn));
    assert!(values(&conn, id).unwrap().is_empty());
    // Tidy still lists what the missing photo holds.
    let list = tidy::list(&old, false).unwrap();
    assert_eq!(list[0].files[0].keeps, ["notes"]);
}

#[test]
fn tidy_says_a_missing_photo_holds_a_title_and_your_fields() {
    use crate::organise::tidy;
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    let story = add(&album, new("Story", FieldKind::Short, &[]));
    set_info(
        &album,
        vec![id],
        patch(json!({ "title": "Heron", "fields": { &story: ["dusk"] } })),
    )
    .unwrap();
    album
        .write_photos(move |tx, touched| {
            tx.execute("UPDATE photos SET missing = 1 WHERE id = ?1", [id])
                .unwrap();
            touched.photo(id);
            Ok(())
        })
        .unwrap();
    let list = tidy::list(&album, false).unwrap();
    assert_eq!(list[0].files[0].keeps, ["title", "your fields"]);
}
