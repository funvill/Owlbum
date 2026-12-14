use owlbum_fixtures::encode::{self, Meta};
use serde_json::json;

use super::*;
use crate::info::fields::{Field, FieldSection, album_fields, set_fields};
use crate::info::travel::{AlbumInfo, info_of};
use crate::sidecar::tests::Fx;
use crate::xmp::Wrapper;

#[test]
fn mwg_names_from_a_sidecar_and_embedded_packet_only_add_people() {
    let fx = Fx::new(&["a.jpg"]);
    let mwg = include_bytes!("../xmp/fixtures/mwg-regions.xmp");
    write_side(&fx, "a.jpg", mwg, 100);
    assert_eq!(fx.scan().read_back, 1);
    assert_eq!(
        held(&fx, "a.jpg").list(Prop::People),
        ["Ada", "Bo & Jo", "Chloë"]
    );
    // A later packet with fewer names must not erase existing names.
    write_side(&fx, "a.jpg", &packet(&[(Prop::People, "Later")], None), 10);
    assert_eq!(fx.scan().read_back, 1);
    let names = held(&fx, "a.jpg");
    for expected in ["Ada", "Bo & Jo", "Chloë", "Later"] {
        assert!(names.list(Prop::People).iter().any(|n| n == expected));
    }
    let image = owlbum_fixtures::picture::quadrants(48, 36);
    let jpeg = encode::jpeg(&image, 90, &Meta::default());
    fs::write(
        fx.root.join("embedded.jpg"),
        metadata::replace_xmp(&jpeg, mwg).unwrap(),
    )
    .unwrap();
    assert_eq!(fx.scan().read_back, 1);
    assert_eq!(
        held(&fx, "embedded.jpg").list(Prop::People),
        ["Ada", "Bo & Jo", "Chloë"]
    );
}

#[test]
fn an_old_read_stamp_imports_mwg_names_once_without_replaying_other_fields() {
    let fx = Fx::new(&["a.jpg"]);
    let mwg = include_str!("../xmp/fixtures/mwg-regions.xmp").replace(
        "<r:Regions rdf:parseType=\"Resource\">",
        "<dc:title xmlns:dc=\"http://purl.org/dc/elements/1.1/\">Old title</dc:title><r:Regions rdf:parseType=\"Resource\">",
    );
    write_side(&fx, "a.jpg", mwg.as_bytes(), 100);
    let image = owlbum_fixtures::picture::quadrants(48, 36);
    let jpeg = encode::jpeg(&image, 90, &Meta::default());
    fs::write(
        fx.root.join("embedded.jpg"),
        metadata::replace_xmp(&jpeg, mwg.as_bytes()).unwrap(),
    )
    .unwrap();
    fx.scan();
    for name in ["a.jpg", "embedded.jpg"] {
        fx.set(name, json!({ "people": ["Mine"], "title": "Typed later" }));
    }
    // Simulate the unversioned stamps written by the previous parser.
    fx.album().db().write(|tx| {
        tx.execute("UPDATE photos SET xmp_key = file_key, sidecar_stamp = replace(sidecar_stamp, 'mwg2:', '')", []).unwrap();
        Ok(())
    }).unwrap();
    assert_eq!(fx.scan().read_back, 2);
    for name in ["a.jpg", "embedded.jpg"] {
        let info = held(&fx, name);
        assert_eq!(info.text(Prop::Title), Some("Typed later"));
        assert_eq!(info.list(Prop::People), ["Ada", "Bo & Jo", "Chloë", "Mine"]);
    }
    // Names removed after this parser saw them do not come back on a rescan.
    fx.set("a.jpg", json!({ "people": ["Mine"] }));
    assert_eq!(fx.scan().read_back, 0);
    assert_eq!(held(&fx, "a.jpg").list(Prop::People), ["Mine"]);
}

/// The faces shown for a photo: name, then x, y, w and h in thousandths.
fn faces(fx: &Fx, name: &str) -> Vec<(String, [i64; 4])> {
    let id = fx.id(name);
    let list = fx
        .album()
        .db()
        .read(move |c| regions::faces::visible(c, id, Vec::new()))
        .unwrap();
    #[allow(clippy::cast_possible_truncation)]
    let k = |v: f64| (v * 1000.0).round() as i64;
    list.unwrap_or_default()
        .into_iter()
        .map(|r| (r.label, [k(r.x), k(r.y), k(r.w), k(r.h)]))
        .collect()
}

fn three() -> Vec<(String, [i64; 4])> {
    vec![
        ("Ada".into(), [150, 200, 100, 200]),
        ("Bo & Jo".into(), [450, 200, 100, 200]),
        ("Chloë".into(), [750, 200, 100, 200]),
    ]
}

const MWG: &str = include_str!("../xmp/fixtures/mwg-regions.xmp");

#[test]
fn named_faces_get_their_place_from_a_sidecar_and_from_the_picture() {
    let fx = Fx::new(&["a.jpg"]);
    write_side(&fx, "a.jpg", MWG.as_bytes(), 100);
    // Stored on its side: the camera was held upright.
    let image = owlbum_fixtures::picture::quadrants(48, 36);
    let meta = Meta {
        orientation: 6,
        ..Meta::default()
    };
    let jpeg = encode::jpeg(&image, 90, &meta);
    fs::write(
        fx.root.join("turned.jpg"),
        metadata::replace_xmp(&jpeg, MWG.as_bytes()).unwrap(),
    )
    .unwrap();
    assert_eq!(fx.scan().read_back, 2);
    assert_eq!(faces(&fx, "a.jpg"), three());
    assert_eq!(
        faces(&fx, "turned.jpg"),
        [
            ("Ada".into(), [600, 150, 200, 100]),
            ("Bo & Jo".into(), [600, 450, 200, 100]),
            ("Chloë".into(), [600, 750, 200, 100]),
        ]
    );
    assert_eq!(fx.scan().read_back, 0);

    // A face shows while its person is among the photo's People.
    fx.set("a.jpg", json!({ "people": ["Ada", "Chloë"] }));
    assert_eq!(
        faces(&fx, "a.jpg"),
        [three()[0].clone(), three()[2].clone()]
    );
    fx.set("a.jpg", json!({ "people": ["ada", "Bo & Jo", "Chloë"] }));
    assert_eq!(faces(&fx, "a.jpg").len(), 3);

    // Moved by the other program, then a packet that says nothing of faces.
    let moved = MWG.replace("a:x=\"0.2\"", "a:x=\"0.3\"");
    write_side(&fx, "a.jpg", moved.as_bytes(), 50);
    assert_eq!(fx.scan().read_back, 1);
    assert_eq!(faces(&fx, "a.jpg")[0].1, [250, 200, 100, 200]);
    write_side(&fx, "a.jpg", &packet(&[(Prop::Title, "T")], None), 10);
    fx.scan();
    assert_eq!(faces(&fx, "a.jpg").len(), 3);
}

/// A RAW file is turned by the same tag its sidecar's faces are.
#[test]
fn faces_beside_a_raw_file_follow_its_orientation() {
    let fx = Fx::new(&["a.jpg"]);
    for (name, orientation) in [("on_side.dng", 6), ("upside_down.dng", 3)] {
        let meta = Meta {
            orientation,
            ..Meta::default()
        };
        let image = owlbum_fixtures::picture::quadrants(48, 36);
        fs::write(fx.root.join(name), owlbum_fixtures::dng::dng(&image, &meta)).unwrap();
        write_side(&fx, name, MWG.as_bytes(), 100);
    }
    assert_eq!(fx.scan().read_back, 2);
    assert_eq!(faces(&fx, "on_side.dng")[0].1, [600, 150, 200, 100]);
    assert_eq!(faces(&fx, "upside_down.dng")[0].1, [750, 600, 100, 200]);
}

#[test]
fn an_album_that_has_the_names_gets_the_places_once_and_no_name_back() {
    let fx = Fx::new(&["a.jpg"]);
    write_side(&fx, "a.jpg", MWG.as_bytes(), 100);
    let image = owlbum_fixtures::picture::quadrants(48, 36);
    let jpeg = encode::jpeg(&image, 90, &Meta::default());
    fs::write(
        fx.root.join("embedded.jpg"),
        metadata::replace_xmp(&jpeg, MWG.as_bytes()).unwrap(),
    )
    .unwrap();
    fx.scan();
    // As the version before left it: names, no places, its own stamps.
    fx.album()
        .db()
        .write(|tx| {
            tx.execute("DELETE FROM regions", []).unwrap();
            tx.execute(
                "UPDATE photos SET xmp_key = replace(xmp_key, 'mwg2:', 'mwg1:'),
                        sidecar_stamp = replace(sidecar_stamp, 'mwg2:', 'mwg1:')",
                [],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
    for name in ["a.jpg", "embedded.jpg"] {
        fx.set(name, json!({ "people": ["Ada", "Chloë"] }));
    }
    // Owlbum writes the sidecar before any scan has read the places.
    crate::sidecar::set_enabled(fx.album(), true).unwrap();
    fx.set("a.jpg", json!({ "title": "Typed first" }));
    fx.settle();
    assert_eq!(fx.scan().read_back, 2);
    for name in ["a.jpg", "embedded.jpg"] {
        assert_eq!(held(&fx, name).list(Prop::People), ["Ada", "Chloë"]);
        assert_eq!(faces(&fx, name), [three()[0].clone(), three()[2].clone()]);
    }
    fx.settle();
    assert_eq!(fx.scan().read_back, 0);
    assert_eq!(faces(&fx, "a.jpg").len(), 2);
}

fn packet(pairs: &[(Prop, &str)], gps: Option<(f64, f64)>) -> Vec<u8> {
    let mut info = Info::default();
    for (p, v) in pairs {
        info.add(*p, v);
    }
    if let Some((lat, lon)) = gps {
        info.set_gps(lat, lon);
    }
    xmp::build(None, &Prop::ALL, &info, Wrapper::Sidecar)
        .unwrap()
        .unwrap()
}

fn held(fx: &Fx, name: &str) -> Info {
    info_of(fx.album(), fx.id(name), AlbumInfo::ALL)
}

/// Writes a sidecar as another program would, at a time of its own.
fn write_side(fx: &Fx, name: &str, bytes: &[u8], age_s: u64) {
    let path = fx.side(name);
    fs::write(&path, bytes).unwrap();
    let when = std::time::SystemTime::now() - std::time::Duration::from_secs(age_s);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

#[test]
fn a_sidecar_seen_for_the_first_time_fills_only_empty_fields() {
    let fx = Fx::new(&["a.jpg", "b.jpg"]);
    fx.set("a.jpg", json!({ "title": "Mine" }));
    let theirs = packet(
        &[
            (Prop::Title, "Theirs"),
            (Prop::Description, "Seen at dusk"),
            (Prop::People, "Ada"),
            (Prop::Rating, "5"),
            (Prop::Location, "Stanley Park"),
        ],
        Some((49.3, -123.14)),
    );
    write_side(&fx, "a.jpg", &theirs, 100);
    write_side(&fx, "b.jpg", &packet(&[(Prop::Rating, "3")], None), 100);
    assert_eq!(fx.scan().read_back, 1);
    let a = held(&fx, "a.jpg");
    assert_eq!(
        a.text(Prop::Title),
        Some("Mine"),
        "typed info is not replaced"
    );
    assert_eq!(a.text(Prop::Description), Some("Seen at dusk"));
    assert_eq!(a.list(Prop::People), ["Ada"]);
    assert_eq!(a.text(Prop::Rating), Some("5"));
    assert_eq!(a.text(Prop::Location), Some("Stanley Park"));
    let (lat, lon) = a.gps().unwrap();
    assert!((lat - 49.3).abs() < 1e-5 && (lon + 123.14).abs() < 1e-5);
    assert!(held(&fx, "b.jpg").is_empty(), "a rating of 3 is no star");
    // Read once: the same file is not read again.
    assert_eq!(fx.scan().read_back, 0);
}

#[test]
fn a_sidecar_changed_later_replaces_what_it_holds_and_nothing_else() {
    let fx = Fx::new(&["a.jpg"]);
    fx.set(
        "a.jpg",
        json!({ "title": "Mine", "notes": "My notes", "star": true }),
    );
    write_side(&fx, "a.jpg", &packet(&[(Prop::Title, "First")], None), 200);
    assert_eq!(fx.scan().read_back, 0);
    // Another program changes the title and says nothing of the notes.
    write_side(
        &fx,
        "a.jpg",
        &packet(&[(Prop::Title, "Second"), (Prop::Rating, "1")], None),
        100,
    );
    assert_eq!(fx.scan().read_back, 1);
    let a = held(&fx, "a.jpg");
    assert_eq!(a.text(Prop::Title), Some("Second"));
    assert_eq!(a.text(Prop::Description), Some("My notes"));
    assert_eq!(
        a.text(Prop::Rating),
        Some("5"),
        "a low rating never takes the star away"
    );
    // Nothing on the undo list.
    assert_eq!(fx.album().undo().len(), 1);
}

#[test]
fn a_pictures_own_packet_is_read_once_and_again_when_the_file_changes() {
    let fx = Fx::new(&["a.jpg"]);
    let img = owlbum_fixtures::picture::quadrants(48, 36);
    let jpeg = encode::jpeg(&img, 90, &Meta::default());
    let with = |title: &str| {
        let p = xmp::build(
            None,
            &Prop::ALL,
            &{
                let mut i = Info::default();
                i.add(Prop::Title, title);
                i.add(Prop::Subject, "owl");
                i
            },
            Wrapper::Embedded,
        )
        .unwrap()
        .unwrap();
        metadata::replace_xmp(&jpeg, &p).unwrap()
    };
    fs::write(fx.root.join("new.jpg"), with("From the file")).unwrap();
    assert_eq!(fx.scan().read_back, 1);
    assert_eq!(
        held(&fx, "new.jpg").text(Prop::Title),
        Some("From the file")
    );
    assert_eq!(fx.scan().read_back, 0);
    // Typed over in Owlbum, then the file is changed by another program.
    fx.set("new.jpg", json!({ "title": "Typed" }));
    assert_eq!(fx.scan().read_back, 0);
    fs::write(fx.root.join("new.jpg"), with("Changed outside, and longer")).unwrap();
    assert_eq!(fx.scan().read_back, 1);
    assert_eq!(
        held(&fx, "new.jpg").text(Prop::Title),
        Some("Changed outside, and longer")
    );
    // A photo with no packet is only noted.
    assert!(held(&fx, "a.jpg").is_empty());
}

#[test]
fn values_go_to_the_owners_fields_by_property_and_by_name() {
    let fx = Fx::new(&["a.jpg"]);
    let mut list = album_fields(fx.album()).unwrap();
    let mut own = |name: &str, kind, property: &str, choices: &[&str]| {
        list.push(Field {
            id: String::new(),
            name: name.into(),
            kind,
            section: FieldSection::Notes,
            enabled: true,
            property: property.into(),
            choices: choices.iter().map(|c| (*c).to_owned()).collect(),
            builtin: false,
            used: 0,
        });
    };
    own("Town", FieldKind::Short, "city", &[]);
    own("Kinds", FieldKind::Many, "keywords", &["Birds", "Sky"]);
    own("Lens", FieldKind::Short, "owlbum", &[]);
    list[0].enabled = false; // Title is off.
    set_fields(fx.album(), list).unwrap();
    let mut info = Info::default();
    info.add(Prop::Title, "Ignored");
    info.add(Prop::City, "Vancouver");
    for k in ["birds", "owl", "SKY"] {
        info.add(Prop::Subject, k);
    }
    info.fields.push(("lens".into(), "rented".into()));
    info.fields.push(("Unknown".into(), "x".into()));
    assert!(apply(fx.album(), fx.id("a.jpg"), &info, false));
    let a = held(&fx, "a.jpg");
    assert_eq!(a.text(Prop::Title), None);
    assert_eq!(a.text(Prop::City), Some("Vancouver"));
    assert_eq!(a.list(Prop::Subject), ["Birds", "Sky"]);
    assert_eq!(a.fields, [("Lens".to_string(), "rented".to_string())]);
    // The same again changes nothing.
    assert!(!apply(fx.album(), fx.id("a.jpg"), &info, true));
}

#[test]
fn with_sidecars_on_a_change_from_outside_is_taken_and_owlbums_values_written_back() {
    let fx = Fx::new(&["a.jpg"]);
    crate::sidecar::set_enabled(fx.album(), true).unwrap();
    fx.set("a.jpg", json!({ "title": "Mine", "notes": "My notes" }));
    fx.settle();
    // Another program rewrites the file with a new title only.
    write_side(&fx, "a.jpg", &packet(&[(Prop::Title, "Theirs")], None), 50);
    assert_eq!(fx.scan().read_back, 1);
    fx.settle();
    let file = xmp::read(&fs::read(fx.side("a.jpg")).unwrap());
    assert_eq!(file.text(Prop::Title), Some("Theirs"));
    assert_eq!(file.text(Prop::Description), Some("My notes"));
    assert_eq!(fx.scan().read_back, 0);
}

#[test]
fn a_view_only_album_reads_nothing_back() {
    let fx = Fx::new(&["a.jpg"]);
    let info = {
        let mut i = Info::default();
        i.add(Prop::Title, "T");
        i
    };
    assert!(!apply(fx.album(), 999, &info, false), "no such photo");
    assert!(!apply(fx.album(), fx.id("a.jpg"), &Info::default(), true));
}

#[test]
fn what_owlbum_derived_does_not_come_back_as_typed() {
    let fx = Fx::new(&["a.jpg"]);
    let mut list = album_fields(fx.album()).unwrap();
    list.push(Field {
        id: String::new(),
        name: "Words".into(),
        kind: FieldKind::Short,
        section: FieldSection::Notes,
        enabled: true,
        property: "keywords".into(),
        choices: Vec::new(),
        builtin: false,
        used: 0,
    });
    set_fields(fx.album(), list).unwrap();
    let id = fx.id("a.jpg");
    // A model's keywords and sentence, the star and a place: all written
    // to the file, none of them typed into Words or Notes.
    fx.album()
        .write_photos(move |tx, _| {
            tx.execute(
                "INSERT INTO tags (photo_id, tagger, tagger_name, model_id, status, description, made_at)
                 VALUES (?1, 'describe', 'Describe', 'm', 'done', 'An owl on a branch.', 5)",
                [id],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO photo_labels (kind, label, photo_id, tagger)
                 VALUES ('keyword', 'barred owl', ?1, 'birds')",
                [id],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
    crate::sidecar::set_enabled(fx.album(), true).unwrap();
    fx.set(
        "a.jpg",
        json!({ "title": "Mine", "star": true, "people": ["Ada"],
                "location": { "lat": 49.3, "lon": -123.1, "name": "Park" } }),
    );
    fx.settle();
    let before = held(&fx, "a.jpg");
    assert_eq!(before.list(Prop::Subject), ["barred owl"]);

    // Another program changes the title and nothing else.
    let theirs = {
        let mut only = Info::default();
        only.add(Prop::Title, "Theirs");
        let file = fs::read(fx.side("a.jpg")).unwrap();
        xmp::build(Some(&file), &[Prop::Title], &only, Wrapper::Sidecar)
            .unwrap()
            .unwrap()
    };
    write_side(&fx, "a.jpg", &theirs, 50);
    assert_eq!(fx.scan().read_back, 1);

    let after = held(&fx, "a.jpg");
    assert_eq!(after.text(Prop::Title), Some("Theirs"));
    let (notes, words): (Option<String>, i64) = fx
        .album()
        .db()
        .read(move |c| {
            Ok(c.query_row(
                "SELECT notes, (SELECT COUNT(*) FROM field_values WHERE photo_id = ?1)
                   FROM photos WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap())
        })
        .unwrap();
    assert_eq!(notes, None, "the model's sentence is not typed notes");
    assert_eq!(words, 0, "the model's keyword is not a typed value");
    assert_eq!(after.list(Prop::Subject), before.list(Prop::Subject));
    assert_eq!(after.list(Prop::People), before.list(Prop::People));
    assert_eq!(after.gps(), before.gps());
}
