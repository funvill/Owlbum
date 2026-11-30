use std::path::{Path, PathBuf};
use std::sync::Mutex;

use owlbum_fixtures::encode::{Meta, jpeg};
use owlbum_fixtures::picture::scene;

use super::*;
use crate::album::{Album, OpenOptions};
use crate::edit::IDENTITY;
use crate::edit::render::render_edit;
use crate::info::exif_list::{ExifField, exif_fields, photo_exif, photo_set_exif};
use crate::media::SaveFormat;
use crate::media::format_by_id;
use crate::scan::memory::Overlay;

#[test]
fn typed_values_are_checked_against_the_tag_kind() {
    assert_eq!(
        parse(Kind::Text, "  Ann Owl  "),
        Ok(("Ann Owl".to_owned(), TagValue::Ascii("Ann Owl".into())))
    );
    assert_eq!(
        parse(Kind::Text, &"x".repeat(MAX_TEXT + 1)),
        Err(text::photo::EXIF_TOO_LONG)
    );
    assert_eq!(parse(Kind::Text, "a\u{7}b"), Err(text::photo::EXIF_CONTROL));
    assert_eq!(
        parse(Kind::Comment, "Héllo"),
        Ok(("Héllo".to_owned(), TagValue::Comment("Héllo".into())))
    );
    assert_eq!(
        parse(Kind::Short, " 400 "),
        Ok(("400".into(), TagValue::Short(400)))
    );
    assert_eq!(
        parse(Kind::Short, "70000"),
        Err(text::photo::EXIF_WHOLE_NUMBER)
    );
    assert_eq!(
        parse(Kind::Short, "-1"),
        Err(text::photo::EXIF_WHOLE_NUMBER)
    );
    assert_eq!(
        parse(Kind::Rational, "1/200"),
        Ok(("1/200".into(), TagValue::Rational(1, 200)))
    );
    assert_eq!(
        parse(Kind::Rational, "2.8"),
        Ok(("28/10".into(), TagValue::Rational(28, 10)))
    );
    assert_eq!(
        parse(Kind::Rational, "35"),
        Ok(("35".into(), TagValue::Rational(35, 1)))
    );
    assert_eq!(parse(Kind::Rational, "-1"), Err(text::photo::EXIF_NUMBER));
    assert_eq!(parse(Kind::Rational, "1/0"), Err(text::photo::EXIF_NUMBER));
    assert_eq!(
        parse(Kind::Rational, "f/2.8"),
        Err(text::photo::EXIF_NUMBER)
    );
    assert_eq!(
        parse(Kind::SRational, "-0.7"),
        Ok(("-7/10".into(), TagValue::SRational(-7, 10)))
    );
    assert_eq!(
        parse(Kind::SRational, "+1/3"),
        Ok(("1/3".into(), TagValue::SRational(1, 3)))
    );
}

#[test]
fn every_row_says_how_it_changes_or_why_not() {
    assert_eq!(
        rule("Image", 0x010f, true, true),
        (Some(ExifEdit::Text), None)
    );
    assert_eq!(
        rule("Exif", 0x829a, true, true),
        (Some(ExifEdit::Number), None)
    );
    assert_eq!(
        rule("Exif", 0x9003, true, true),
        (Some(ExifEdit::Date), None)
    );
    assert_eq!(
        rule("Image", 0x010f, true, false),
        (None, Some(ExifLock::Format))
    );
    assert_eq!(
        rule("Exif", 0x8827, false, true),
        (None, Some(ExifLock::Value))
    );
    assert_eq!(
        rule("GPS", 0x0002, true, true),
        (None, Some(ExifLock::Place))
    );
    assert_eq!(
        rule("Image", 0x0132, true, true),
        (None, Some(ExifLock::Date))
    );
    assert_eq!(
        rule("Exif", 0x9004, true, true),
        (None, Some(ExifLock::Date))
    );
    assert_eq!(
        rule("Image", 0x0112, true, true),
        (None, Some(ExifLock::Structure))
    );
    assert_eq!(
        rule("Exif", 0x927c, true, true),
        (None, Some(ExifLock::Structure))
    );
    assert_eq!(
        rule("Interop", 0x0001, true, true),
        (None, Some(ExifLock::Structure))
    );
    assert_eq!(
        rule("Exif", 0x9209, true, true),
        (None, Some(ExifLock::Other))
    );
}

#[test]
fn a_user_comment_reads_as_text() {
    assert_eq!(
        comment_text(b"ASCII\0\0\0Hello\0").as_deref(),
        Some("Hello")
    );
    assert_eq!(comment_text(b"\0\0\0\0\0\0\0\0Hi").as_deref(), Some("Hi"));
    let mut le = b"UNICODE\0".to_vec();
    let mut be = le.clone();
    for u in "Été".encode_utf16() {
        le.extend(u.to_le_bytes());
        be.extend(u.to_be_bytes());
    }
    assert_eq!(comment_text(&le).as_deref(), Some("Été"));
    assert_eq!(comment_text(&be).as_deref(), Some("Été"));
    assert_eq!(comment_text(b"JIS\0\0\0\0\0abc"), None);
    assert_eq!(comment_text(b"ASCII"), None);
}

/// An album with one JPEG carrying camera EXIF, as the scanner would list
/// it. The album is listed first so it closes before its folder goes.
struct Fixture {
    album: Album,
    tmp: tempfile::TempDir,
    id: i64,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let meta = Meta {
            make: Some("Owlcam"),
            model: Some("Hoot 7"),
            lens: Some("Owlcam 35mm"),
            taken: Some("2024:06:12 14:03:00".into()),
            exposure: Some([1, 200]),
            f_number_x10: Some(28),
            iso: Some(200),
            focal_mm: Some(35),
            ..Meta::default()
        };
        std::fs::write(tmp.path().join("a.jpg"), jpeg(&scene(3, 32, 24), 90, &meta)).unwrap();
        let album = Album::open(tmp.path(), &OpenOptions::default()).unwrap();
        let id = album
            .write_photos(|tx, touched| {
                tx.execute_batch(
                    "INSERT INTO photos (rel_path, rel_dir, file_name, size, mtime_ms, file_key, thumb_key,
                                         kind, format, width, height, scan_version, captured_at)
                     VALUES ('a.jpg', '', 'a.jpg', 1, 1, 'fk', 'tk', 'image', 'jpeg', 32, 24, 1,
                             '2024-06-12T14:03:00');",
                )
                .unwrap();
                let id = tx.last_insert_rowid();
                touched.photo(id);
                Ok(id)
            })
            .unwrap();
        Self { album, tmp, id }
    }

    fn path(&self) -> PathBuf {
        self.tmp.path().join("a.jpg")
    }

    fn fields(&self) -> Vec<ExifField> {
        photo_exif(&self.album, &Mutex::new(Overlay::default()), self.id).unwrap()
    }

    fn field(&self, name: &str) -> ExifField {
        self.fields().into_iter().find(|f| f.name == name).unwrap()
    }

    fn set(&self, group: &str, tag: u16, value: Option<&str>) -> AppResult<InfoChanged> {
        photo_set_exif(
            &self.album,
            &Mutex::new(Overlay::default()),
            self.id,
            group,
            tag,
            value.map(str::to_owned),
        )
    }
}

fn field<'a>(fields: &'a [ExifField], name: &str) -> &'a ExifField {
    fields
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("{name} is listed"))
}

#[test]
fn the_rows_say_which_can_change() {
    let f = Fixture::new();
    let fields = f.fields();
    assert_eq!(field(&fields, "Model").edit, Some(ExifEdit::Text));
    assert_eq!(field(&fields, "Model").tag, 0x0110);
    assert_eq!(field(&fields, "ExposureTime").edit, Some(ExifEdit::Number));
    assert_eq!(
        field(&fields, "ISOSpeedRatings").edit,
        Some(ExifEdit::Number)
    );
    assert_eq!(
        field(&fields, "DateTimeOriginal").edit,
        Some(ExifEdit::Date)
    );
    assert_eq!(field(&fields, "ModifyDate").lock, Some(ExifLock::Date));
    assert_eq!(field(&fields, "ExifOffset").lock, Some(ExifLock::Structure));
    assert!(fields.iter().all(|f| f.file_value.is_none()));
}

#[test]
fn a_typed_value_is_kept_in_the_album_and_the_file_is_not_touched() {
    let f = Fixture::new();
    let before = std::fs::read(f.path()).unwrap();
    let revision = f.album.revision();

    let changed = f.set("Image", 0x0110, Some(" Hoot 8 ")).unwrap();
    assert_eq!(changed.changed, vec![f.id]);
    assert!(changed.revision > revision);
    let model = f.field("Model");
    assert_eq!(model.value, "Hoot 8");
    assert_eq!(model.file_value.as_deref(), Some("Hoot 7"));
    assert_eq!(
        std::fs::read(f.path()).unwrap(),
        before,
        "the file is unchanged"
    );

    // The same value again changes nothing.
    assert!(
        f.set("Image", 0x0110, Some("Hoot 8"))
            .unwrap()
            .changed
            .is_empty()
    );
    // The file's value stores nothing: the row is back to the file's.
    f.set("Image", 0x0110, Some("Hoot 7")).unwrap();
    assert_eq!(f.field("Model").file_value, None);
    // Null goes back to the file's value too.
    f.set("Exif", 0x829a, Some("1/100")).unwrap();
    assert_eq!(f.field("ExposureTime").value, "1/100");
    f.set("Exif", 0x829a, None).unwrap();
    assert_eq!(f.field("ExposureTime").value, "1/200");
    assert_eq!(f.field("ExposureTime").file_value, None);
}

#[test]
fn values_that_break_the_rules_or_tags_that_cannot_change_are_refused() {
    let f = Fixture::new();
    let e = f.set("Exif", 0x8827, Some("lots")).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidExif);
    assert_eq!(e.message, text::photo::EXIF_WHOLE_NUMBER);
    let e = f.set("Image", 0x0112, Some("1")).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidExif);
    // An editable tag the file does not have is not a row to change.
    let e = f.set("Image", 0x013b, Some("Ann")).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidExif);
}

#[test]
fn the_date_taken_is_the_typed_date() {
    let f = Fixture::new();
    f.set("Exif", 0x9003, Some("2020-01-02 03:04:05")).unwrap();
    let detail =
        crate::info::detail::photo_detail(&f.album, &Mutex::new(Overlay::default()), f.id).unwrap();
    assert_eq!(detail.date.typed.as_deref(), Some("2020-01-02T03:04:05"));
    let row = f.field("DateTimeOriginal");
    assert_eq!(row.value, "2020-01-02 03:04:05");
    assert!(row.file_value.is_some());
    let e = f.set("Exif", 0x9003, Some("soon")).unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidDate);
    f.set("Exif", 0x9003, None).unwrap();
    assert_eq!(f.field("DateTimeOriginal").file_value, None);
}

/// The fields of `bytes` written to a file named `name`.
fn fields_of(dir: &Path, name: &str, bytes: &[u8]) -> Vec<ExifField> {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    exif_fields(&path, name.rsplit('.').next().unwrap())
}

#[test]
fn saved_files_and_copies_carry_the_typed_values() {
    let f = Fixture::new();
    f.set("Image", 0x0110, Some("Hoot 8")).unwrap();
    f.set("Exif", 0xa434, Some("Owlcam 50mm f/1.4 with a long name"))
        .unwrap();
    f.set("Exif", 0x829a, Some("1/100")).unwrap();
    f.set("Exif", 0x829d, Some("4")).unwrap();
    f.set("Exif", 0x8827, Some("800")).unwrap();
    f.set("Exif", 0x9003, Some("2020-01-02 03:04:05")).unwrap();
    let overrides = overrides_of(&f.album, f.id);
    assert_eq!(overrides.len(), 6);

    let out = tempfile::tempdir().unwrap();
    let jpeg_format = format_by_id("jpeg").unwrap();
    let check = |fields: &[ExifField]| {
        assert_eq!(field(fields, "Make").value, "Owlcam", "untouched tags stay");
        assert_eq!(field(fields, "Model").value, "Hoot 8");
        assert_eq!(
            field(fields, "LensModel").value,
            "Owlcam 50mm f/1.4 with a long name"
        );
        assert_eq!(field(fields, "ExposureTime").value, "1/100");
        assert_eq!(field(fields, "FNumber").value, "4");
        assert_eq!(field(fields, "ISOSpeedRatings").value, "800");
        assert_eq!(
            field(fields, "DateTimeOriginal").value,
            "2020-01-02 03:04:05"
        );
    };
    for (target, name) in [
        (SaveFormat::Jpeg, "out.jpg"),
        (SaveFormat::Png, "out.png"),
        (SaveFormat::Webp, "out.webp"),
    ] {
        let written = out.path().join(format!("render-{name}"));
        render_edit(
            &f.path(),
            jpeg_format,
            &IDENTITY,
            target,
            &written,
            &overrides,
        )
        .unwrap();
        let bytes = std::fs::read(&written).unwrap();
        check(&fields_of(out.path(), name, &bytes));

        // The rewritten file's block put into the file of the same pixels.
        let kept = crate::edit::metadata::read(&written).with_overrides(vec![TagOverride {
            dir: TagDir::Main,
            tag: 0x0110,
            value: TagValue::Ascii("Hoot 9".into()),
        }]);
        let block = kept.exif_overridden().unwrap();
        let spliced = crate::edit::metadata::replace_exif(&bytes, &block).unwrap();
        let again = fields_of(out.path(), &format!("again-{name}"), &spliced);
        assert_eq!(field(&again, "Model").value, "Hoot 9");
        assert_eq!(field(&again, "ExposureTime").value, "1/100");
        // The pixels decode the same.
        assert_eq!(
            image::load_from_memory(&spliced).unwrap().to_rgb8(),
            image::load_from_memory(&bytes).unwrap().to_rgb8()
        );
    }
}
