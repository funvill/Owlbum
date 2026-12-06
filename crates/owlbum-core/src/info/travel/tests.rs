use std::path::Path;

use serde_json::json;

use super::*;
use crate::album::{Album, OpenOptions};
use crate::info::fields::{FieldKind, album_fields, set_fields};
use crate::info::typed::{InfoPatch, set_info};

fn album(dir: &Path) -> Album {
    Album::open(dir, &OpenOptions::default()).unwrap()
}

fn photo(album: &Album, name: &str) -> i64 {
    let name = name.to_owned();
    album
        .write_photos(move |tx, touched| {
            tx.execute(
                "INSERT INTO photos (rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                     kind, format, width, height, scan_version, gps_lat, gps_lon)
                 VALUES (?1, '', ?1, 1, 1, 'fk', 'tk', 'image', 'jpeg', 10, 10, 1, 49.25, -123.1)",
                [&name],
            )
            .unwrap();
            let id = tx.last_insert_rowid();
            touched.photo(id);
            Ok(id)
        })
        .unwrap()
}

fn set(album: &Album, id: i64, v: serde_json::Value) {
    let patch: InfoPatch = serde_json::from_value(v).unwrap();
    set_info(album, vec![id], patch).unwrap();
}

fn add_field(
    album: &Album,
    name: &str,
    kind: FieldKind,
    property: &str,
    section: FieldSection,
) -> String {
    let mut list = album_fields(album).unwrap();
    list.push(Field {
        id: String::new(),
        name: name.to_owned(),
        kind,
        section,
        enabled: true,
        property: property.to_owned(),
        choices: if kind.is_list() {
            vec!["a".into(), "b".into()]
        } else {
            Vec::new()
        },
        builtin: false,
        used: 0,
    });
    set_fields(album, list)
        .unwrap()
        .fields
        .last()
        .unwrap()
        .id
        .clone()
}

fn tags(album: &Album, id: i64) {
    album
        .write_photos(move |tx, _| {
            tx.execute(
                "INSERT INTO tags (photo_id, tagger, tagger_name, model_id, status, description, made_at)
                 VALUES (?1, 'describe', 'Describe', 'm', 'done', 'An owl on a branch.', 5)",
                [id],
            )
            .unwrap();
            for (label, tagger) in [("barred owl", "birds"), ("night", "keywords"), ("brown", "colour")] {
                tx.execute(
                    "INSERT INTO photo_labels (kind, label, photo_id, tagger) VALUES ('keyword', ?1, ?2, ?3)",
                    rusqlite::params![label, id, tagger],
                )
            .unwrap();
            }
            tx.execute(
                "INSERT INTO photo_labels (kind, label, photo_id, tagger) VALUES ('object', 'branch', ?1, 'describe')",
                [id],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
}

#[test]
fn everything_typed_and_found_is_gathered() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    let lens = add_field(
        &album,
        "Lens",
        FieldKind::Short,
        "owlbum",
        FieldSection::Notes,
    );
    let city = add_field(
        &album,
        "Town",
        FieldKind::Short,
        "city",
        FieldSection::Place,
    );
    let kinds = add_field(
        &album,
        "Kinds",
        FieldKind::Many,
        "keywords",
        FieldSection::Notes,
    );
    set(
        &album,
        id,
        json!({ "title": "Owl", "notes": "Seen at dusk", "star": true, "people": ["Ada", "Bo"],
                "fields": { lens: ["rented"], city: ["Vancouver"], kinds: ["b", "a"] } }),
    );
    tags(&album, id);
    let info = info_of(&album, id, AlbumInfo::ALL);
    assert_eq!(info.text(Prop::Title), Some("Owl"));
    assert_eq!(info.text(Prop::Description), Some("Seen at dusk"));
    assert_eq!(info.text(Prop::Rating), Some("5"));
    assert_eq!(info.list(Prop::People), ["Ada", "Bo"]);
    assert_eq!(info.text(Prop::City), Some("Vancouver"));
    assert_eq!(info.list(Prop::Subject), ["b", "a", "barred owl", "night"]);
    assert_eq!(info.text(Prop::AltText), Some("An owl on a branch."));
    assert_eq!(info.fields, [("Lens".to_string(), "rented".to_string())]);
    let (lat, lon) = info.gps().unwrap();
    assert!((lat - 49.25).abs() < 1e-6 && (lon + 123.1).abs() < 1e-6);
}

#[test]
fn each_choice_leaves_its_part_out() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    let city = add_field(
        &album,
        "Town",
        FieldKind::Short,
        "city",
        FieldSection::Place,
    );
    set(
        &album,
        id,
        json!({ "title": "Owl", "star": true, "people": ["Ada"], "fields": { city: ["Vancouver"] } }),
    );
    tags(&album, id);
    assert!(info_of(&album, id, AlbumInfo::NONE).is_empty());
    let no_place = info_of(&album, id, AlbumInfo::ALL.without_place());
    assert_eq!(no_place.gps(), None);
    assert_eq!(no_place.text(Prop::City), None);
    assert_eq!(no_place.text(Prop::Title), Some("Owl"));
    let only = |what: AlbumInfo| info_of(&album, id, what).held();
    assert_eq!(
        only(AlbumInfo {
            typed: true,
            ..AlbumInfo::NONE
        }),
        [Prop::Title]
    );
    assert_eq!(
        only(AlbumInfo {
            star: true,
            ..AlbumInfo::NONE
        }),
        [Prop::Rating]
    );
    assert_eq!(
        only(AlbumInfo {
            people: true,
            ..AlbumInfo::NONE
        }),
        [Prop::People]
    );
    assert_eq!(
        only(AlbumInfo {
            keywords: true,
            ..AlbumInfo::NONE
        }),
        [Prop::Subject]
    );
    assert_eq!(
        only(AlbumInfo {
            description: true,
            ..AlbumInfo::NONE
        }),
        [Prop::AltText]
    );
}

#[test]
fn a_field_turned_off_is_not_written_and_two_fields_share_a_property() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    let more = add_field(
        &album,
        "More",
        FieldKind::Long,
        "description",
        FieldSection::Notes,
    );
    set(
        &album,
        id,
        json!({ "title": "Owl", "notes": "One", "fields": { more: ["Two"] } }),
    );
    let info = info_of(&album, id, AlbumInfo::ALL);
    assert_eq!(info.text(Prop::Description), Some("One\n\nTwo"));
    let mut list = album_fields(&album).unwrap();
    list[0].enabled = false;
    set_fields(&album, list).unwrap();
    assert_eq!(info_of(&album, id, AlbumInfo::ALL).text(Prop::Title), None);
}

#[test]
fn a_photo_that_is_not_there_has_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    assert!(info_of(&album, 99, AlbumInfo::ALL).is_empty());
}

#[test]
fn a_copy_takes_the_typed_date_and_the_names_of_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let album = album(dir.path());
    let id = photo(&album, "a.jpg");
    // Nothing typed: the place gives its names, and there is no date.
    let info = copy_info_of(&album, id, AlbumInfo::ALL);
    // The nearest city the data holds, which can be a district of one.
    assert!(info.text(Prop::City).is_some());
    assert_eq!(info.text(Prop::State), Some("British Columbia"));
    assert_eq!(info.text(Prop::Country), Some("Canada"));
    assert_eq!(info.text(Prop::DateCreated), None);
    // A sidecar of the album takes neither.
    let mine = info_of(&album, id, AlbumInfo::ALL);
    assert_eq!(mine.text(Prop::City), None);
    assert_eq!(mine.text(Prop::Country), None);

    // The owner's own town wins; the rest is still looked up.
    let town = add_field(
        &album,
        "Town",
        FieldKind::Short,
        "city",
        FieldSection::Place,
    );
    set(
        &album,
        id,
        json!({ "date_override": "2021-08-23T18:02:26", "fields": { town: ["Kitsilano"] } }),
    );
    let info = copy_info_of(&album, id, AlbumInfo::ALL);
    assert_eq!(info.text(Prop::City), Some("Kitsilano"));
    assert_eq!(info.text(Prop::Country), Some("Canada"));
    assert_eq!(info.text(Prop::DateCreated), Some("2021-08-23T18:02:26"));
    assert_eq!(
        info_of(&album, id, AlbumInfo::ALL).text(Prop::DateCreated),
        None
    );

    // Without the place there are no names; without what was typed, no date.
    let no_place = copy_info_of(&album, id, AlbumInfo::ALL.without_place());
    assert!(no_place.text(Prop::Country).is_none() && no_place.text(Prop::City).is_none());
    let untyped = copy_info_of(
        &album,
        id,
        AlbumInfo {
            typed: false,
            ..AlbumInfo::ALL
        },
    );
    assert_eq!(untyped.text(Prop::DateCreated), None);
    assert!(copy_info_of(&album, id, AlbumInfo::NONE).is_empty());
}

#[test]
fn the_newest_sentence_of_any_tagger_is_the_alt_text() {
    let tmp = tempfile::tempdir().unwrap();
    let album = album(tmp.path());
    let id = photo(&album, "a.jpg");
    // The built-in describer's sentence, then a Local program's, later.
    album
        .write_photos(move |tx, _| {
            for (tagger, text, at) in [
                ("describe", "A bird with a pink beak.", 5),
                ("t-mine", "A bald eagle on a branch.", 9),
                ("t-off", "Not done.", 12),
            ] {
                let status = if tagger == "t-off" { "failed" } else { "done" };
                tx.execute(
                    "INSERT INTO tags (photo_id, tagger, tagger_name, model_id, status, description, made_at)
                     VALUES (?1, ?2, ?2, 'm', ?3, ?4, ?5)",
                    rusqlite::params![id, tagger, status, text, at],
                )
                .unwrap();
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(
        copy_info_of(&album, id, AlbumInfo::ALL).text(Prop::AltText),
        Some("A bald eagle on a branch.")
    );
}
