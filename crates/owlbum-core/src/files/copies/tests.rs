use std::cell::Cell;
use std::time::{Duration, SystemTime};

use image::RgbImage;
use owlbum_fixtures::encode::{self, Meta};

use super::*;
use crate::edit::metadata::{exif_of, xmp_of};
use crate::media::exif::{Dir, Exif as Tags};
use crate::media::format_by_id;

fn camera() -> Meta {
    Meta {
        make: Some("Owlcam"),
        model: Some("Hoot 7"),
        taken: Some("2024:06:01 10:20:30".into()),
        gps: Some((48_858_000, 2_294_000)),
        ..Meta::default()
    }
}

/// A picture of noise, which JPEG cannot squeeze much.
fn noise(w: u32, h: u32) -> RgbImage {
    let mut seed = 0x2545_f491_u32;
    RgbImage::from_fn(w, h, |_, _| {
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed & 0xff) as u8
        };
        image::Rgb([next(), next(), next()])
    })
}

struct Setup {
    tmp: tempfile::TempDir,
}

impl Setup {
    fn new() -> Self {
        Self {
            tmp: tempfile::tempdir().unwrap(),
        }
    }

    fn out(&self) -> PathBuf {
        self.tmp.path().join("out")
    }

    /// A photo file named `name` with `bytes`, of format `format`.
    fn photo(&self, name: &str, format: &str, bytes: &[u8]) -> CopySource {
        let dir = self.tmp.path().join("album");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        fs::write(&path, bytes).unwrap();
        CopySource {
            path,
            name: name.to_owned(),
            id: 1,
            kind: MediaKind::Image,
            format: format_by_id(format),
            animated: false,
            edit: None,
            overrides: Vec::new(),
            info: Info::default(),
            place: None,
            title: None,
        }
    }

    fn opts(&self, mode: CopyMode) -> CopyOptions {
        CopyOptions {
            folder: Some(self.out().display().to_string()),
            mode,
            ..CopyOptions::default()
        }
    }
}

fn run(items: &[CopySource], opts: &CopyOptions) -> SavedCopies {
    save_copies(items, opts, &AtomicBool::new(false), &|_| {}).unwrap()
}

fn size_of(bytes: &[u8]) -> (u32, u32) {
    let img = image::load_from_memory(bytes).unwrap();
    (img.width(), img.height())
}

#[test]
fn original_copies_are_exact_keep_the_modified_time_and_never_overwrite() {
    let s = Setup::new();
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &camera());
    let item = s.photo("IMG_1.JPG", "jpeg", &bytes);
    let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    fs::File::options()
        .write(true)
        .open(&item.path)
        .unwrap()
        .set_modified(when)
        .unwrap();
    fs::create_dir_all(s.out()).unwrap();
    fs::write(s.out().join("IMG_1.JPG"), b"already here").unwrap();

    let out = run(&[item.clone(), item], &s.opts(CopyMode::Original));

    assert_eq!(out.saved, 2);
    assert!(out.failed.is_empty());
    assert_eq!(
        fs::read(s.out().join("IMG_1.JPG")).unwrap(),
        b"already here"
    );
    for name in ["IMG_1 (2).JPG", "IMG_1 (3).JPG"] {
        let copy = s.out().join(name);
        assert_eq!(fs::read(&copy).unwrap(), bytes, "{name} is exact");
        assert_eq!(fs::metadata(&copy).unwrap().modified().unwrap(), when);
    }
    assert_eq!(out.first, Some(s.out().join("IMG_1 (2).JPG")));
}

#[test]
fn remove_all_metadata_leaves_no_exif_or_xmp() {
    let s = Setup::new();
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &camera());
    assert!(exif_of(&bytes).is_some());
    let item = s.photo("a.jpg", "jpeg", &bytes);
    let opts = CopyOptions {
        metadata: CopyMetadata::None,
        ..s.opts(CopyMode::Changed)
    };

    assert_eq!(run(&[item], &opts).saved, 1);

    let copy = fs::read(s.out().join("a.jpg")).unwrap();
    assert_eq!(exif_of(&copy), None);
    assert_eq!(xmp_of(&copy), None);
    assert!(!copy.windows(4).any(|w| w == b"Exif"));
    assert_eq!(size_of(&copy), (40, 30));
}

#[test]
fn remove_location_only_keeps_the_camera_but_not_the_gps() {
    let s = Setup::new();
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &camera());
    let before = Tags::parse(&exif_of(&bytes).unwrap()).unwrap();
    assert!(
        before.get(Dir::Gps, 0x0002).is_some(),
        "the original has a place"
    );
    let item = s.photo("a.jpg", "jpeg", &bytes);
    let opts = CopyOptions {
        metadata: CopyMetadata::NoLocation,
        ..s.opts(CopyMode::Changed)
    };

    run(&[item], &opts);

    let copy = fs::read(s.out().join("a.jpg")).unwrap();
    let after = Tags::parse(&exif_of(&copy).unwrap()).unwrap();
    assert_eq!(after.text(Dir::Main, 0x010f), Some("Owlcam"));
    assert!(
        after.tags().iter().all(|(d, _, _)| *d != Dir::Gps),
        "no GPS tag"
    );
}

#[test]
fn an_xmp_packet_that_names_a_place_is_left_out_with_the_location() {
    let xmp = b"<x:xmpmeta><rdf:Description exif:GPSLatitude=\"48,51N\"/></x:xmpmeta>".to_vec();
    let plain = b"<x:xmpmeta><rdf:Description xmp:Rating=\"5\"/></x:xmpmeta>".to_vec();
    let with = |x: &[u8]| {
        let tmp = tempfile::tempdir().unwrap();
        let png = metadata::png_with_xmp(
            encode::png_rgb(&owlbum_fixtures::picture::quadrants(4, 4)),
            x,
        );
        let file = tmp.path().join("a.png");
        fs::write(&file, png).unwrap();
        metadata::read(&file)
    };
    assert_eq!(with(&xmp).without_location().xmp, None);
    assert_eq!(with(&plain).without_location().xmp, Some(plain));
}

#[test]
fn a_size_limit_is_met_by_lowering_quality_then_size() {
    let s = Setup::new();
    let bytes = encode::jpeg(&noise(600, 400), 98, &Meta::default());
    let limit = 60_000u64;
    assert!(bytes.len() as u64 > limit * 3, "the original is well over");
    let item = s.photo("big.jpg", "jpeg", &bytes);
    let opts = CopyOptions {
        limit: true,
        max_mb: 1,
        ..s.opts(CopyMode::Changed)
    };
    // 1 MB is the smallest choice; test the loop with a smaller limit.
    let kept = Kept::default();
    let spec = CopySpec {
        edit: &PhotoEdit::default(),
        target: SaveFormat::Jpeg,
        quality: 90,
        lossy_webp: false,
        srgb: false,
        long_edge: None,
        max_bytes: Some(limit),
        kept: &kept,
    };
    let small = render::render_copy(&item.path, item.format.unwrap(), &spec).unwrap();
    assert!(small.len() as u64 <= limit, "{} bytes", small.len());
    let (w, h) = size_of(&small);
    assert!(w < 600 && h < 400, "made smaller: {w}x{h}");
    assert!(
        (f64::from(w) / f64::from(h) - 1.5).abs() < 0.02,
        "aspect kept"
    );

    // A file already under the limit is copied as it is.
    assert_eq!(run(&[item], &opts).saved, 1);
    assert_eq!(fs::read(s.out().join("big.jpg")).unwrap(), bytes);
}

#[test]
fn make_smaller_sets_the_longest_side_and_never_enlarges() {
    let s = Setup::new();
    let big = s.photo(
        "big.png",
        "png",
        &encode::png_rgb(&owlbum_fixtures::picture::quadrants(300, 200)),
    );
    let tiny = s.photo(
        "tiny.png",
        "png",
        &encode::png_rgb(&owlbum_fixtures::picture::quadrants(30, 20)),
    );
    let opts = CopyOptions {
        resize: true,
        long_edge: 150,
        ..s.opts(CopyMode::Changed)
    };

    assert_eq!(run(&[big, tiny], &opts).saved, 2);

    assert_eq!(
        size_of(&fs::read(s.out().join("big.png")).unwrap()),
        (150, 100)
    );
    assert_eq!(
        size_of(&fs::read(s.out().join("tiny.png")).unwrap()),
        (30, 20)
    );
}

#[test]
fn edits_are_drawn_when_asked_and_jpeg_changes_the_extension() {
    let s = Setup::new();
    let mut item = s.photo(
        "p.png",
        "png",
        &encode::png_rgb(&owlbum_fixtures::picture::quadrants(40, 20)),
    );
    item.edit = Some(PhotoEdit {
        rotate: 90,
        ..PhotoEdit::default()
    });
    let opts = CopyOptions {
        format: CopyFormat::Jpeg,
        ..s.opts(CopyMode::Changed)
    };
    run(std::slice::from_ref(&item), &opts);
    assert_eq!(size_of(&fs::read(s.out().join("p.jpg")).unwrap()), (20, 40));

    let opts = CopyOptions {
        edits: false,
        ..opts
    };
    run(&[item], &opts);
    assert_eq!(
        size_of(&fs::read(s.out().join("p (2).jpg")).unwrap()),
        (40, 20)
    );
}

#[test]
fn a_tiff_changed_copy_is_a_png() {
    let s = Setup::new();
    let item = s.photo(
        "scan.tif",
        "tiff",
        &encode::tiff(&owlbum_fixtures::picture::quadrants(20, 10)),
    );
    let opts = CopyOptions {
        metadata: CopyMetadata::None,
        ..s.opts(CopyMode::Changed)
    };
    assert_eq!(run(&[item], &opts).saved, 1);
    assert_eq!(
        size_of(&fs::read(s.out().join("scan.png")).unwrap()),
        (20, 10)
    );
}

#[test]
fn videos_are_copied_only_as_originals() {
    let s = Setup::new();
    let mut video = s.photo("clip.mp4", "mp4", b"not really a video");
    video.kind = MediaKind::Video;

    let out = run(std::slice::from_ref(&video), &s.opts(CopyMode::Changed));
    assert_eq!((out.saved, out.skipped), (0, 1));
    assert!(!s.out().join("clip.mp4").exists());

    let out = run(&[video], &s.opts(CopyMode::Original));
    assert_eq!((out.saved, out.skipped), (1, 0));
    assert_eq!(
        fs::read(s.out().join("clip.mp4")).unwrap(),
        b"not really a video"
    );
}

#[test]
fn a_photo_that_fails_is_reported_and_the_job_goes_on() {
    let s = Setup::new();
    let broken = s.photo("broken.jpg", "jpeg", b"not a jpeg");
    let good = s.photo(
        "good.png",
        "png",
        &encode::png_rgb(&owlbum_fixtures::picture::quadrants(8, 8)),
    );
    let opts = CopyOptions {
        metadata: CopyMetadata::None,
        ..s.opts(CopyMode::Changed)
    };
    let out = run(&[broken, good], &opts);
    assert_eq!(out.saved, 1);
    assert_eq!(out.failed.len(), 1);
    assert_eq!(out.failed[0].name, "broken.jpg");
    assert!(!s.out().join("broken.jpg").exists(), "no half-written copy");
}

#[test]
fn cancel_stops_before_the_next_photo() {
    let s = Setup::new();
    let a = s.photo(
        "a.png",
        "png",
        &encode::png_rgb(&owlbum_fixtures::picture::quadrants(8, 8)),
    );
    let b = s.photo(
        "b.png",
        "png",
        &encode::png_rgb(&owlbum_fixtures::picture::quadrants(8, 8)),
    );
    let stop = AtomicBool::new(false);
    let seen = Cell::new(0);
    let out = save_copies(&[a, b], &s.opts(CopyMode::Original), &stop, &|p| {
        if p.current.is_some() {
            seen.set(seen.get() + 1);
            // Cancel pressed while the first photo is being copied.
            stop.store(true, Ordering::SeqCst);
        }
    })
    .unwrap();
    assert!(out.cancelled);
    assert_eq!(out.saved, 1);
    assert_eq!(seen.get(), 1);
    assert!(!s.out().join("b.png").exists());
}

#[test]
fn no_folder_and_numbers_out_of_range_are_refused() {
    let s = Setup::new();
    let item = s.photo(
        "a.png",
        "png",
        &encode::png_rgb(&owlbum_fixtures::picture::quadrants(8, 8)),
    );
    let none = CopyOptions::default();
    let e = save_copies(
        std::slice::from_ref(&item),
        &none,
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotAFolder);
    let bad = CopyOptions {
        quality: 10,
        ..s.opts(CopyMode::Changed)
    };
    let e = save_copies(&[item], &bad, &AtomicBool::new(false), &|_| {}).unwrap_err();
    assert_eq!(e.code, ErrorCode::SettingOutOfRange);
}

#[test]
fn numbered_names_go_before_the_extension() {
    assert_eq!(
        numbered("IMG_1", ".JPG", 1, CopyNames::Original),
        "IMG_1.JPG"
    );
    assert_eq!(
        numbered("IMG_1", ".JPG", 3, CopyNames::Original),
        "IMG_1 (3).JPG"
    );
    assert_eq!(split_name("archive.tar.gz"), ("archive.tar", ".gz"));
    assert_eq!(split_name(".hidden"), (".hidden", ""));
    assert_eq!(split_name("noext"), ("noext", ""));
}

#[test]
fn png_and_webp_copies_take_their_extension_and_keep_the_metadata() {
    let s = Setup::new();
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &camera());
    let item = s.photo("IMG_1.JPG", "jpeg", &bytes);
    for (format, name, magic) in [
        (CopyFormat::Png, "IMG_1.png", &b"\x89PNG"[..]),
        (CopyFormat::Webp, "IMG_1.webp", &b"RIFF"[..]),
    ] {
        let opts = CopyOptions {
            format,
            ..s.opts(CopyMode::Changed)
        };
        assert_eq!(run(std::slice::from_ref(&item), &opts).saved, 1);
        let copy = fs::read(s.out().join(name)).unwrap();
        assert!(copy.starts_with(magic), "{name} is written as {format:?}");
        assert_eq!(size_of(&copy), (40, 30));
        let tags = Tags::parse(&exif_of(&copy).expect("EXIF kept")).unwrap();
        assert_eq!(tags.text(Dir::Main, 0x010f), Some("Owlcam"));
    }
}

#[test]
fn a_png_copy_of_a_16_bit_png_keeps_16_bits() {
    let s = Setup::new();
    let item = s.photo(
        "deep.png",
        "png",
        &encode::png_rgb16(&owlbum_fixtures::picture::quadrants(20, 10)),
    );
    let opts = CopyOptions {
        format: CopyFormat::Png,
        metadata: CopyMetadata::None,
        ..s.opts(CopyMode::Changed)
    };
    assert_eq!(run(&[item], &opts).saved, 1);
    let copy = fs::read(s.out().join("deep.png")).unwrap();
    let img = image::load_from_memory(&copy).unwrap();
    assert_eq!(img.color(), image::ColorType::Rgb16);
}

#[test]
fn the_chosen_format_of_a_photo_already_in_it_copies_it_exactly() {
    let s = Setup::new();
    let bytes = encode::png_rgb(&owlbum_fixtures::picture::quadrants(8, 8));
    let item = s.photo("a.PNG", "png", &bytes);
    let opts = CopyOptions {
        format: CopyFormat::Png,
        ..s.opts(CopyMode::Changed)
    };
    assert_eq!(run(&[item], &opts).saved, 1);
    assert_eq!(fs::read(s.out().join("a.PNG")).unwrap(), bytes);
}

#[test]
fn a_size_limit_on_webp_makes_the_picture_smaller() {
    let s = Setup::new();
    let item = s.photo("n.png", "png", &encode::png_rgb(&noise(300, 200)));
    let limit = 40_000u64;
    let kept = Kept::default();
    let spec = CopySpec {
        edit: &PhotoEdit::default(),
        target: SaveFormat::Webp,
        quality: 90,
        lossy_webp: false,
        srgb: false,
        long_edge: None,
        max_bytes: Some(limit),
        kept: &kept,
    };
    let small = render::render_copy(&item.path, item.format.unwrap(), &spec).unwrap();
    assert!(small.starts_with(b"RIFF"));
    assert!(small.len() as u64 <= limit, "{} bytes", small.len());
    let (w, h) = size_of(&small);
    assert!(w < 300 && h < 200, "made smaller: {w}x{h}");
}

#[test]
fn every_format_value_reads_back_and_old_settings_still_load() {
    for (format, text) in [
        (CopyFormat::Keep, "keep"),
        (CopyFormat::Jpeg, "jpeg"),
        (CopyFormat::Png, "png"),
        (CopyFormat::Webp, "webp"),
        (CopyFormat::Tiff, "tiff"),
    ] {
        assert_eq!(serde_json::to_value(format).unwrap(), text);
    }
    // A value saved before issue 279.
    let old: CopyOptions =
        serde_json::from_str(r#"{ "mode": "changed", "format": "jpeg", "quality": 80 }"#).unwrap();
    assert_eq!(old.format, CopyFormat::Jpeg);
    assert_eq!(old.quality, 80);
    assert_eq!(old.max_mb, 20);
}

fn typed_model() -> Vec<crate::edit::metadata::TagOverride> {
    use crate::edit::metadata::{TagDir, TagOverride, TagValue};
    vec![TagOverride {
        dir: TagDir::Main,
        tag: 0x0110,
        value: TagValue::Ascii("Hoot 8".into()),
    }]
}

#[test]
fn typed_exif_values_reach_a_copy_without_drawing_it_again() {
    let s = Setup::new();
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &camera());
    let mut item = s.photo("a.jpg", "jpeg", &bytes);
    item.overrides = typed_model();
    assert_eq!(run(&[item], &s.opts(CopyMode::Changed)).saved, 1);

    let copy = fs::read(s.out().join("a.jpg")).unwrap();
    assert_ne!(copy, bytes, "not an exact copy");
    let after = Tags::parse(&exif_of(&copy).unwrap()).unwrap();
    assert_eq!(after.text(Dir::Main, 0x0110), Some("Hoot 8"));
    assert_eq!(after.text(Dir::Main, 0x010f), Some("Owlcam"));
    // The compressed pixels are the original's, byte for byte.
    assert_eq!(&copy[copy.len() - 200..], &bytes[bytes.len() - 200..]);
}

#[test]
fn typed_exif_values_go_with_location_removed_but_not_with_all_metadata_removed() {
    let s = Setup::new();
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &camera());
    let mut item = s.photo("a.jpg", "jpeg", &bytes);
    item.overrides = typed_model();
    let opts = CopyOptions {
        metadata: CopyMetadata::NoLocation,
        ..s.opts(CopyMode::Changed)
    };
    run(&[item.clone()], &opts);
    let copy = fs::read(s.out().join("a.jpg")).unwrap();
    let after = Tags::parse(&exif_of(&copy).unwrap()).unwrap();
    assert_eq!(after.text(Dir::Main, 0x0110), Some("Hoot 8"));
    assert!(after.tags().iter().all(|(d, _, _)| *d != Dir::Gps));

    let opts = CopyOptions {
        metadata: CopyMetadata::None,
        ..s.opts(CopyMode::Changed)
    };
    run(&[item], &opts);
    assert_eq!(exif_of(&fs::read(s.out().join("a (2).jpg")).unwrap()), None);
}

fn tiff_opts(s: &Setup) -> CopyOptions {
    CopyOptions {
        format: CopyFormat::Tiff,
        ..s.opts(CopyMode::Changed)
    }
}

/// The TIFF at `name`, decoded, and its tags.
fn tiff_copy(s: &Setup, name: &str) -> (image::DynamicImage, Tags, Vec<u8>) {
    let copy = fs::read(s.out().join(name)).unwrap();
    let img = image::load_from_memory(&copy).unwrap();
    let tags = Tags::parse(&copy).unwrap();
    (img, tags, copy)
}

/// How many samples are not an 8-bit value widened to 16 bits.
fn deep_samples(img: &image::DynamicImage) -> usize {
    img.to_rgb16().iter().filter(|&&v| v % 257 != 0).count()
}

#[test]
fn a_tiff_copy_of_a_raw_is_developed_in_16_bits() {
    use crate::media::{Samples, format_of};
    use owlbum_fixtures::encode::Meta;
    let s = Setup::new();
    let picture = image::RgbImage::from_fn(96, 64, |x, y| {
        image::Rgb([60 + (x + y) as u8, 90 + (x / 2) as u8, 80 + y as u8])
    });
    let dng = owlbum_fixtures::dng::dng(
        &picture,
        &Meta {
            make: Some("Owlbum"),
            taken: Some("2024:06:12 14:03:00".into()),
            ..Meta::default()
        },
    );
    let item = s.photo("IMG_1.dng", "dng", &dng);
    // The camera's embedded picture is full size, so it is what every
    // other copy is made from; it has 8 bits.
    let handler = format_of("IMG_1.dng").unwrap().handler;
    let usual = handler.source(&item.path).unwrap();
    assert!(matches!(usual.samples, Samples::U8(_)));
    assert_eq!(run(&[item], &tiff_opts(&s)).saved, 1);
    let (img, tags, _) = tiff_copy(&s, "IMG_1.tif");
    assert_eq!(img.color(), image::ColorType::Rgb16);
    assert!(deep_samples(&img) > 1000, "{} deep", deep_samples(&img));
    assert_eq!(tags.text(Dir::Main, 0x010f), Some("Owlbum"));
    assert_eq!(tags.text(Dir::Exif, 0x9003), Some("2024:06:12 14:03:00"));
    assert_eq!(tags.int(Dir::Main, 0x0112), Some(1));
}

#[test]
fn a_tiff_copy_keeps_every_16_bit_sample_and_transparency() {
    let s = Setup::new();
    let deep = image::ImageBuffer::from_fn(70, 150, |x, y| {
        image::Rgba([
            (x * 911) as u16,
            (y * 433) as u16,
            (x * y * 7) as u16,
            0xffff - (x * 301) as u16,
        ])
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba16(deep.clone())
        .write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let item = s.photo("deep.png", "png", &png);
    assert_eq!(run(&[item], &tiff_opts(&s)).saved, 1);
    let (img, _, _) = tiff_copy(&s, "deep.tif");
    assert_eq!(img.color(), image::ColorType::Rgba16);
    assert!(img.to_rgba16() == deep, "every sample is the source's");
}

#[test]
fn a_tiff_copy_of_a_jpeg_keeps_its_metadata_and_says_srgb() {
    use image::ImageDecoder;
    let s = Setup::new();
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &camera());
    let item = s.photo("IMG_1.JPG", "jpeg", &bytes);
    assert_eq!(run(&[item], &tiff_opts(&s)).saved, 1);
    let (img, tags, copy) = tiff_copy(&s, "IMG_1.tif");
    assert_eq!(img.color(), image::ColorType::Rgb16);
    assert_eq!((img.width(), img.height()), (40, 30));
    assert_eq!(tags.text(Dir::Main, 0x010f), Some("Owlcam"));
    let mut d = image::codecs::tiff::TiffDecoder::new(io::Cursor::new(&copy)).unwrap();
    let icc = d.icc_profile().unwrap().expect("a profile");
    assert!(crate::media::colour::is_srgb(Some(&icc)));
}

#[test]
fn a_tiff_copy_without_metadata_is_still_a_whole_tiff() {
    let s = Setup::new();
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &camera());
    let item = s.photo("a.jpg", "jpeg", &bytes);
    let opts = CopyOptions {
        metadata: CopyMetadata::None,
        ..tiff_opts(&s)
    };
    assert_eq!(run(&[item], &opts).saved, 1);
    let (img, tags, _) = tiff_copy(&s, "a.tif");
    assert_eq!((img.width(), img.height()), (40, 30));
    assert_eq!(tags.text(Dir::Main, 0x010f), None);
}

#[test]
fn a_smaller_tiff_copy_stays_deep_and_meets_a_size_limit() {
    let s = Setup::new();
    let deep = image::ImageBuffer::from_fn(400, 300, |x, y| {
        image::Rgb([(x * 163) as u16, (y * 217) as u16, ((x + y) * 93) as u16])
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb16(deep)
        .write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let item = s.photo("deep.png", "png", &png);
    let opts = CopyOptions {
        resize: true,
        long_edge: 100,
        ..tiff_opts(&s)
    };
    assert_eq!(run(std::slice::from_ref(&item), &opts).saved, 1);
    let (img, _, _) = tiff_copy(&s, "deep.tif");
    assert_eq!((img.width(), img.height()), (100, 75));
    assert!(deep_samples(&img) > 10_000);
    let kept = Kept::default();
    let spec = CopySpec {
        edit: &PhotoEdit::default(),
        target: SaveFormat::Tiff,
        quality: 90,
        lossy_webp: false,
        srgb: false,
        long_edge: None,
        max_bytes: Some(50_000),
        kept: &kept,
    };
    let small = render::render_copy(&item.path, item.format.unwrap(), &spec).unwrap();
    assert!(small.len() <= 50_000, "{} bytes", small.len());
}

#[test]
fn a_tiff_chosen_as_tiff_becomes_16_bits() {
    let s = Setup::new();
    let mut tif = Vec::new();
    image::DynamicImage::ImageRgb8(owlbum_fixtures::picture::quadrants(20, 10))
        .write_to(&mut io::Cursor::new(&mut tif), image::ImageFormat::Tiff)
        .unwrap();
    let item = s.photo("scan.tif", "tiff", &tif);
    assert_eq!(run(&[item], &tiff_opts(&s)).saved, 1);
    let (img, _, _) = tiff_copy(&s, "scan.tif");
    assert_eq!(img.color(), image::ColorType::Rgb16);
}

/// A hand check (issue 309): `OWLBUM_RAWS=<folder> OWLBUM_OUT=<folder>
/// cargo test --release -p owlbum-core --lib real_raws_to_tiff -- --ignored
/// --nocapture` writes each RAW of a folder as a TIFF.
#[test]
#[ignore = "a hand check with real RAW files"]
fn real_raws_to_tiff() {
    let dir = std::env::var_os("OWLBUM_RAWS").expect("OWLBUM_RAWS");
    let out = std::env::var("OWLBUM_OUT").expect("OWLBUM_OUT");
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let item = CopySource {
            format: crate::media::format_of(&name),
            path,
            name,
            id: 1,
            kind: MediaKind::Raw,
            animated: false,
            edit: None,
            overrides: Vec::new(),
            info: Info::default(),
            place: None,
            title: None,
        };
        let opts = CopyOptions {
            folder: Some(out.clone()),
            mode: CopyMode::Changed,
            format: CopyFormat::Tiff,
            ..CopyOptions::default()
        };
        let t = std::time::Instant::now();
        println!("{:?} in {:?}", run(&[item], &opts), t.elapsed());
    }
}

// --- The album's info (issue 312) ---------------------------------------

use crate::xmp::Prop;

fn owl_info() -> Info {
    let mut info = Info::default();
    info.add(Prop::Title, "Barred owl");
    info.add(Prop::Subject, "owl");
    info.add(Prop::People, "Ada");
    info.add(Prop::Location, "Stanley Park");
    info.set_gps(49.3, -123.14);
    info
}

/// A packet another program wrote, with a property Owlbum does not know.
const THEIRS: &[u8] = b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:crs=\"http://ns.adobe.com/camera-raw-settings/1.0/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\" crs:Exposure2012=\"+0.35\" photoshop:City=\"Paris\"><dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">Old</rdf:li></rdf:Alt></dc:title></rdf:Description></rdf:RDF></x:xmpmeta>";

/// Everything in a JPEG from its first scan on: the pixels as stored.
fn scan_of(jpeg: &[u8]) -> &[u8] {
    let at = jpeg.windows(2).rposition(|w| w == [0xff, 0xda]).unwrap();
    &jpeg[at..]
}

#[test]
fn album_info_reaches_a_copy_without_drawing_it_again() {
    let s = Setup::new();
    for (name, format, bytes) in [
        ("a.jpg", "jpeg", encode::jpeg(&noise(40, 30), 90, &camera())),
        ("b.png", "png", encode::png_rgb(&noise(8, 8))),
        (
            "c.png",
            "png",
            metadata::png_with_xmp(encode::png_rgb(&noise(8, 8)), THEIRS),
        ),
        (
            "d.jpg",
            "jpeg",
            encode::jpeg(&noise(40, 30), 90, &Meta::default()),
        ),
    ] {
        let mut item = s.photo(name, format, &bytes);
        item.info = owl_info();
        assert_eq!(run(&[item], &s.opts(CopyMode::Changed)).saved, 1, "{name}");
        let copy = fs::read(s.out().join(name)).unwrap();
        let back = xmp::read(&xmp_of(&copy).unwrap());
        assert_eq!(back.text(Prop::Title), Some("Barred owl"), "{name}");
        assert_eq!(back.list(Prop::People), ["Ada"], "{name}");
        assert!(back.gps().is_some(), "{name}");
        // The picture is the original's, byte for byte.
        if format == "jpeg" {
            assert_eq!(scan_of(&copy), scan_of(&bytes), "{name}");
            assert_eq!(exif_of(&copy), exif_of(&bytes), "{name}");
        } else {
            assert_eq!(
                image::load_from_memory(&copy).unwrap().to_rgb8(),
                image::load_from_memory(&bytes).unwrap().to_rgb8()
            );
        }
        image::load_from_memory(&copy).unwrap();
    }
    // Another program's properties stay; the title Owlbum holds replaces
    // the file's.
    let merged =
        String::from_utf8(xmp_of(&fs::read(s.out().join("c.png")).unwrap()).unwrap()).unwrap();
    assert!(
        merged.contains("crs:Exposure2012=\"+0.35\"")
            && merged.contains("photoshop:City=\"Paris\"")
    );
    assert!(!merged.contains("Old"));
}

#[test]
fn album_info_reaches_drawn_copies_in_every_format() {
    let s = Setup::new();
    let bytes = encode::jpeg(&noise(40, 30), 90, &camera());
    for (format, ext) in [
        (CopyFormat::Jpeg, "jpg"),
        (CopyFormat::Png, "png"),
        (CopyFormat::Webp, "webp"),
    ] {
        let mut item = s.photo(&format!("p-{ext}.jpg"), "jpeg", &bytes);
        item.info = owl_info();
        let opts = CopyOptions {
            format,
            resize: true,
            long_edge: 20,
            ..s.opts(CopyMode::Changed)
        };
        assert_eq!(run(&[item], &opts).saved, 1);
        let name = if ext == "jpg" {
            format!("p-{ext}.jpg")
        } else {
            format!("p-{ext}.{ext}")
        };
        let copy = fs::read(s.out().join(name)).unwrap();
        let back = xmp::read(&xmp_of(&copy).unwrap());
        assert_eq!(back.text(Prop::Title), Some("Barred owl"), "{ext}");
        assert_eq!(back.list(Prop::Subject), ["owl"], "{ext}");
    }
}

#[test]
fn album_info_goes_with_all_file_metadata_removed() {
    let s = Setup::new();
    let bytes = encode::jpeg(&noise(40, 30), 90, &camera());
    let mut item = s.photo("a.jpg", "jpeg", &bytes);
    item.info = owl_info();
    let opts = CopyOptions {
        metadata: CopyMetadata::None,
        ..s.opts(CopyMode::Changed)
    };
    assert_eq!(run(&[item], &opts).saved, 1);
    let copy = fs::read(s.out().join("a.jpg")).unwrap();
    assert_eq!(exif_of(&copy), None);
    assert_eq!(
        xmp::read(&xmp_of(&copy).unwrap()).text(Prop::Title),
        Some("Barred owl")
    );
}

#[test]
fn remove_location_only_takes_the_place_out_of_the_packet_and_keeps_the_rest() {
    let s = Setup::new();
    let png = metadata::png_with_xmp(encode::png_rgb(&noise(8, 8)), THEIRS);
    let mut item = s.photo("a.png", "png", &png);
    let opts = CopyOptions {
        metadata: CopyMetadata::NoLocation,
        ..s.opts(CopyMode::Changed)
    };
    // What the command gathers for these choices has no place in it.
    assert!(!opts.album_info().place);
    item.info.add(Prop::Title, "Barred owl");
    assert_eq!(run(&[item], &opts).saved, 1);
    let packet =
        String::from_utf8(xmp_of(&fs::read(s.out().join("a.png")).unwrap()).unwrap()).unwrap();
    assert!(!packet.contains("Paris"));
    assert!(packet.contains("crs:Exposure2012") && packet.contains("Barred owl"));
}

#[test]
fn a_sidecar_goes_beside_each_copy_that_has_info() {
    let s = Setup::new();
    let bytes = encode::jpeg(&noise(40, 30), 90, &camera());
    let mut with = s.photo("a.jpg", "jpeg", &bytes);
    with.info = owl_info();
    let without = s.photo("b.jpg", "jpeg", &bytes);
    let opts = CopyOptions {
        sidecar: true,
        ..s.opts(CopyMode::Original)
    };
    assert_eq!(opts.album_info(), AlbumInfo::ALL);
    assert_eq!(s.opts(CopyMode::Original).album_info(), AlbumInfo::NONE);
    assert_eq!(run(&[with, without], &opts).saved, 2);
    // The copy is still exact; the info is in the file beside it.
    assert_eq!(fs::read(s.out().join("a.jpg")).unwrap(), bytes);
    let side = fs::read(s.out().join("a.jpg.xmp")).unwrap();
    assert!(side.starts_with(b"<?xml"));
    assert_eq!(xmp::read(&side).text(Prop::Title), Some("Barred owl"));
    assert!(!s.out().join("b.jpg.xmp").exists());
}

#[test]
fn a_packet_too_large_for_a_jpeg_segment_gives_way_to_the_albums_info() {
    let s = Setup::new();
    let big = String::from_utf8(THEIRS.to_vec())
        .unwrap()
        .replace("+0.35", &"9".repeat(70_000));
    let jpeg = encode::jpeg(&noise(40, 30), 90, &camera());
    let png = metadata::png_with_xmp(encode::png_rgb(&noise(8, 8)), big.as_bytes());
    let mut item = s.photo("a.png", "png", &png);
    item.info = owl_info();
    let opts = CopyOptions {
        format: CopyFormat::Jpeg,
        ..s.opts(CopyMode::Changed)
    };
    assert_eq!(run(&[item], &opts).saved, 1);
    let copy = fs::read(s.out().join("a.jpg")).unwrap();
    let packet = xmp_of(&copy).unwrap();
    assert!(packet.len() < 10_000);
    assert_eq!(xmp::read(&packet).text(Prop::Title), Some("Barred owl"));
    drop(jpeg);
}

#[test]
fn old_settings_without_the_album_choices_write_everything_but_no_sidecar() {
    let o: CopyOptions = serde_json::from_str(r#"{"mode":"changed","metadata":"keep"}"#).unwrap();
    assert_eq!(o.album, AlbumInfo::ALL);
    assert!(!o.sidecar);
}

fn gps_of(bytes: &[u8]) -> (f64, f64, String, String) {
    let tags = Tags::parse(&exif_of(bytes).unwrap()).unwrap();
    let deg = |tag: u16| {
        let v = tags.get(Dir::Gps, tag).unwrap().numbers();
        v[0].unwrap() + v[1].unwrap() / 60.0 + v[2].unwrap() / 3600.0
    };
    let side = |tag: u16| tags.text(Dir::Gps, tag).unwrap().to_owned();
    (deg(2), deg(4), side(1), side(3))
}

#[test]
fn the_albums_place_replaces_the_cameras_in_a_copy() {
    let s = Setup::new();
    let bytes = encode::jpeg(&noise(40, 30), 90, &camera());
    // Same pixels: the block is rewritten in place. Smaller: it is drawn.
    for (name, resize) in [("same.jpg", false), ("small.jpg", true)] {
        let mut item = s.photo(name, "jpeg", &bytes);
        item.place = Some((-33.8568, 151.2153));
        let opts = CopyOptions {
            resize,
            long_edge: 20,
            ..s.opts(CopyMode::Changed)
        };
        assert_eq!(run(&[item], &opts).saved, 1);
        let copy = fs::read(s.out().join(name)).unwrap();
        let (lat, lon, ns, ew) = gps_of(&copy);
        assert!(
            (lat - 33.8568).abs() < 1e-6 && (lon - 151.2153).abs() < 1e-6,
            "{name}: {lat} {lon}"
        );
        assert_eq!((ns.as_str(), ew.as_str()), ("S", "E"), "{name}");
        let tags = Tags::parse(&exif_of(&copy).unwrap()).unwrap();
        assert_eq!(tags.text(Dir::Main, 0x010f), Some("Owlcam"));
        if !resize {
            assert_eq!(scan_of(&copy), scan_of(&bytes));
        }
    }
    // With the location removed, the album's place is not written either.
    let mut item = s.photo("none.jpg", "jpeg", &bytes);
    item.place = Some((-33.8568, 151.2153));
    let opts = CopyOptions {
        metadata: CopyMetadata::NoLocation,
        ..s.opts(CopyMode::Changed)
    };
    run(&[item], &opts);
    let copy = fs::read(s.out().join("none.jpg")).unwrap();
    let tags = Tags::parse(&exif_of(&copy).unwrap()).unwrap();
    assert!(tags.tags().iter().all(|(d, _, _)| *d != Dir::Gps));
}

/// A hand check with a reader that is not Owlbum (issue 312): writes a
/// copy in every format and a sidecar into `OWLBUM_OUT`, for ExifTool.
#[test]
#[ignore = "a hand check with ExifTool"]
fn copies_for_another_reader() {
    let out = std::env::var("OWLBUM_OUT").expect("OWLBUM_OUT");
    let s = Setup::new();
    let bytes = encode::jpeg(&noise(40, 30), 90, &camera());
    let mut info = owl_info();
    info.add(Prop::Description, "Seen at dusk & gone by dawn");
    info.add(Prop::AltText, "An owl on a branch");
    info.add(Prop::Rating, "5");
    info.add(Prop::City, "Vancouver");
    info.fields.push(("Lens".into(), "rented".into()));
    for (name, format, resize) in [
        ("same.jpg", CopyFormat::Keep, false),
        ("drawn.jpg", CopyFormat::Jpeg, true),
        ("drawn.png", CopyFormat::Png, true),
        ("drawn.webp", CopyFormat::Webp, true),
        ("drawn.tif", CopyFormat::Tiff, true),
    ] {
        let mut item = s.photo(name, "jpeg", &bytes);
        item.info = info.clone();
        item.place = Some((49.3, -123.14));
        let opts = CopyOptions {
            folder: Some(out.clone()),
            format,
            resize,
            long_edge: 20,
            sidecar: name == "same.jpg",
            ..s.opts(CopyMode::Changed)
        };
        assert_eq!(run(&[item], &opts).saved, 1, "{name}");
    }
}

// Issue 313: what a preset can say.

fn has(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn a_webp_kept_in_its_own_format_stays_lossless() {
    let s = Setup::new();
    let item = s.photo("a.webp", "webp", &encode::webp(&noise(320, 240)));
    let opts = CopyOptions {
        format: CopyFormat::Keep,
        lossless: false,
        resize: true,
        long_edge: 160,
        ..s.opts(CopyMode::Changed)
    };
    assert_eq!(run(&[item], &opts).saved, 1);
    let copy = fs::read(s.out().join("a.webp")).unwrap();
    assert!(has(&copy, b"VP8L") && !has(&copy, b"VP8 "));
    assert_eq!(size_of(&copy), (160, 120));
}

#[test]
fn a_lossy_webp_is_smaller_keeps_its_metadata_and_reads_back() {
    let s = Setup::new();
    let bytes = encode::jpeg(&noise(320, 240), 95, &camera());
    let mut item = s.photo("a.jpg", "jpeg", &bytes);
    item.info = owl_info();
    let webp = |lossless: bool, quality: u8| {
        let opts = CopyOptions {
            format: CopyFormat::Webp,
            lossless,
            quality,
            folder: Some(
                s.out()
                    .join(format!("{lossless}{quality}"))
                    .display()
                    .to_string(),
            ),
            ..s.opts(CopyMode::Changed)
        };
        assert_eq!(run(std::slice::from_ref(&item), &opts).saved, 1);
        fs::read(PathBuf::from(opts.folder.unwrap()).join("a.webp")).unwrap()
    };
    let lossless = webp(true, 85);
    let lossy = webp(false, 85);
    let rough = webp(false, 50);
    assert!(
        lossy.len() < lossless.len() / 2,
        "{} against {}",
        lossy.len(),
        lossless.len()
    );
    assert!(rough.len() < lossy.len(), "quality changes the size");
    assert!(has(&lossy[12..40], b"VP8X"), "the extended header");
    assert!(has(&lossy, b"VP8 "), "a lossy picture");
    assert_eq!(size_of(&lossy), (320, 240));
    let tags = Tags::parse(&exif_of(&lossy).expect("EXIF kept")).unwrap();
    assert_eq!(tags.text(Dir::Main, 0x010f), Some("Owlcam"));
    let info = xmp::read(&xmp_of(&lossy).expect("XMP kept"));
    assert_eq!(info.text(Prop::Title), owl_info().text(Prop::Title));
}

#[test]
fn a_size_limit_on_a_lossy_webp_is_met() {
    let s = Setup::new();
    let bytes = encode::jpeg(&noise(400, 300), 95, &Meta::default());
    let item = s.photo("a.jpg", "jpeg", &bytes);
    let kept = Kept::default();
    let spec = CopySpec {
        edit: &PhotoEdit::default(),
        target: SaveFormat::Webp,
        quality: 90,
        lossy_webp: true,
        srgb: false,
        long_edge: None,
        max_bytes: Some(20_000),
        kept: &kept,
    };
    let small = render::render_copy(&item.path, item.format.unwrap(), &spec).unwrap();
    assert!(small.len() <= 20_000, "{} bytes", small.len());
}

#[test]
fn convert_to_srgb_embeds_the_srgb_profile() {
    let s = Setup::new();
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &camera());
    let item = s.photo("a.jpg", "jpeg", &bytes);
    for (srgb, expect) in [(false, false), (true, true)] {
        let opts = CopyOptions {
            format: CopyFormat::Webp,
            lossless: false,
            srgb,
            folder: Some(s.out().join(format!("{srgb}")).display().to_string()),
            ..s.opts(CopyMode::Changed)
        };
        run(std::slice::from_ref(&item), &opts);
        let copy = fs::read(PathBuf::from(opts.folder.unwrap()).join("a.webp")).unwrap();
        assert_eq!(has(&copy, b"ICCP"), expect, "srgb {srgb}");
    }
}

#[test]
fn slugs_are_lower_case_words_joined_by_hyphens() {
    assert_eq!(slug("Great blue heron at dusk"), "great-blue-heron-at-dusk");
    assert_eq!(slug("  Café “Zoë” — Ærø, 2024! "), "cafe-zoe-aero-2024");
    assert_eq!(slug("IMG_1234"), "img-1234");
    assert_eq!(slug("?!"), "photo");
    assert_eq!(slug("The heron's nest"), "the-herons-nest");
    assert_eq!(slug("The heron’s nest"), "the-herons-nest");
    assert_eq!(slug("CON"), "con-photo");
    assert_eq!(slug("Com1"), "com1-photo");
    assert_eq!(slug("Common"), "common");
    assert_eq!(slug("com\u{b9}"), "com\u{b9}-photo");
    assert_eq!(slug("re\u{301}sume\u{301}"), "resume");
    let long = slug(&"\u{1f600}\u{4e2d}".repeat(60));
    assert!(long.len() <= 200 && !long.is_empty());
    assert_eq!(slug(&"word ".repeat(40)).chars().count(), 79);
    assert_eq!(
        numbered("heron", ".webp", 2, CopyNames::Title),
        "heron-2.webp"
    );
}

#[test]
fn copies_named_from_the_title_never_replace_one_another() {
    let s = Setup::new();
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &camera());
    let titled = |file: &str, title: Option<&str>| {
        s.photo(file, "jpeg", &bytes)
            .titled(title.map(str::to_owned))
    };
    let items = [
        titled("IMG_1.JPG", Some("Great blue heron")),
        titled("IMG_2.JPG", Some("Great Blue Heron!")),
        titled("IMG_3.JPG", None),
    ];
    let opts = CopyOptions {
        format: CopyFormat::Webp,
        lossless: false,
        names: CopyNames::Title,
        ..s.opts(CopyMode::Changed)
    };
    assert_eq!(run(&items, &opts).saved, 3);
    for name in [
        "great-blue-heron.webp",
        "great-blue-heron-2.webp",
        "img-3.webp",
    ] {
        assert!(s.out().join(name).exists(), "{name}");
    }
    // An exact copy keeps its own extension as it is.
    let exact = CopyOptions {
        names: CopyNames::Title,
        ..s.opts(CopyMode::Original)
    };
    run(&items[..1], &exact);
    assert!(s.out().join("great-blue-heron.JPG").exists());
}

#[test]
fn private_camera_details_leave_no_bytes_behind() {
    let s = Setup::new();
    let meta = Meta {
        serial: Some("SN-4471-OWL"),
        owner: Some("Ada Lovelace"),
        lens: Some("Hoot 100-400"),
        ..camera()
    };
    let bytes = encode::jpeg(&owlbum_fixtures::picture::quadrants(40, 30), 90, &meta);
    assert!(has(&bytes, b"SN-4471-OWL") && has(&bytes, b"Ada Lovelace"));
    let item = s.photo("a.jpg", "jpeg", &bytes);
    for format in [
        CopyFormat::Keep,
        CopyFormat::Webp,
        CopyFormat::Png,
        CopyFormat::Tiff,
    ] {
        let opts = CopyOptions {
            format,
            private: true,
            folder: Some(s.out().join(format!("{format:?}")).display().to_string()),
            ..s.opts(CopyMode::Changed)
        };
        assert_eq!(
            run(std::slice::from_ref(&item), &opts).saved,
            1,
            "{format:?}"
        );
        let dir = PathBuf::from(opts.folder.unwrap());
        let copy = fs::read(fs::read_dir(dir).unwrap().next().unwrap().unwrap().path()).unwrap();
        assert!(!has(&copy, b"SN-4471-OWL"), "{format:?}: the serial number");
        assert!(!has(&copy, b"Ada Lovelace"), "{format:?}: the owner");
        // A TIFF is its own EXIF block.
        let block = exif_of(&copy).unwrap_or_else(|| copy.clone());
        let tags = Tags::parse(&block).unwrap();
        assert_eq!(tags.text(Dir::Main, 0x010f), Some("Owlcam"), "{format:?}");
        assert_eq!(
            tags.text(Dir::Exif, 0xa434),
            Some("Hoot 100-400"),
            "{format:?}"
        );
        assert!(
            tags.get(Dir::Gps, 0x0002).is_some(),
            "{format:?}: the place stays"
        );
    }
}

#[test]
fn the_star_has_its_own_choice() {
    assert!(
        !AlbumInfo {
            star: false,
            ..AlbumInfo::ALL
        }
        .is_none()
    );
    let old: CopyOptions =
        serde_json::from_str(r#"{"album":{"typed":true,"people":false}}"#).unwrap();
    assert!(
        old.album.star,
        "settings from before issue 313 write the star"
    );
    assert!(old.lossless && !old.srgb && !old.private);
    assert_eq!(old.names, CopyNames::Original);
    // Before issue 313 the star went with what was typed.
    let off: CopyOptions = serde_json::from_str(r#"{"album":{"typed":false}}"#).unwrap();
    assert!(!off.album.star && off.album.place);
    let own: CopyOptions =
        serde_json::from_str(r#"{"album":{"typed":false,"star":true}}"#).unwrap();
    assert!(own.album.star && !own.album.typed);
}

/// By hand: writes a Website gallery export of a large, turned photo with
/// private details into `OWLBUM_OUT`, for ExifTool to read (issue 313).
#[test]
#[ignore = "writes into OWLBUM_OUT"]
fn website_gallery_for_another_reader() {
    let out = std::env::var("OWLBUM_OUT").expect("OWLBUM_OUT");
    let s = Setup::new();
    let meta = Meta {
        serial: Some("SN-4471-OWL"),
        owner: Some("Ada Lovelace"),
        lens: Some("Hoot 100-400"),
        orientation: 6,
        exposure: Some([1, 1000]),
        f_number_x10: Some(63),
        iso: Some(640),
        focal_mm: Some(435),
        ..camera()
    };
    let bytes = encode::jpeg(&noise(4000, 3000), 92, &meta);
    let mut info = Info::default();
    info.add(Prop::Title, "Great blue heron at dusk");
    info.add(Prop::Description, "Fishing in the shallows.");
    info.add(Prop::Subject, "birds");
    info.add(Prop::Location, "Stanley Park");
    info.add(Prop::City, "Vancouver");
    let item = s
        .photo("IMG_0001.JPG", "jpeg", &bytes)
        .titled(Some("Great blue heron at dusk".into()));
    let item = CopySource { info, ..item };
    let opts = CopyOptions {
        folder: Some(out),
        ..crate::files::presets::built_in().remove(0).options
    };
    assert_eq!(run(&[item], &opts).saved, 1);
}

/// By hand: a Website gallery export of the JPEG named in `OWLBUM_IN`
/// (a real camera's file) into `OWLBUM_OUT`.
#[test]
#[ignore = "reads OWLBUM_IN and writes into OWLBUM_OUT"]
fn website_gallery_of_a_real_file() {
    let source = PathBuf::from(std::env::var("OWLBUM_IN").expect("OWLBUM_IN"));
    let out = std::env::var("OWLBUM_OUT").expect("OWLBUM_OUT");
    let s = Setup::new();
    let item = s
        .photo("real.jpg", "jpeg", &fs::read(source).unwrap())
        .titled(Some("A real camera's photo".into()));
    let opts = CopyOptions {
        folder: Some(out),
        ..crate::files::presets::built_in().remove(0).options
    };
    assert_eq!(run(&[item], &opts).saved, 1);
}

/// A packet with a rating, keywords and a person another program wrote.
const RATED: &[u8] = b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:crs=\"http://ns.adobe.com/camera-raw-settings/1.0/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\" crs:Exposure2012=\"+0.35\" xmp:Rating=\"0\"><dc:subject><rdf:Bag><rdf:li>peacock</rdf:li></rdf:Bag></dc:subject><Iptc4xmpExt:PersonInImage><rdf:Bag><rdf:li>Grace</rdf:li></rdf:Bag></Iptc4xmpExt:PersonInImage></rdf:Description></rdf:RDF></x:xmpmeta>";

fn rated_copy(album: AlbumInfo, info: Info) -> String {
    let s = Setup::new();
    let png = metadata::png_with_xmp(encode::png_rgb(&noise(8, 8)), RATED);
    let mut item = s.photo("a.png", "png", &png);
    item.info = info;
    let opts = CopyOptions {
        album,
        ..s.opts(CopyMode::Changed)
    };
    assert_eq!(run(&[item], &opts).saved, 1);
    let copy = fs::read(s.out().join("a.png")).unwrap();
    image::load_from_memory(&copy).unwrap();
    String::from_utf8(xmp_of(&copy).unwrap()).unwrap()
}

#[test]
fn an_unticked_part_is_taken_out_of_the_files_own_packet() {
    let gallery = AlbumInfo {
        star: false,
        people: false,
        keywords: false,
        ..AlbumInfo::ALL
    };
    let mut titled = Info::default();
    titled.add(Prop::Title, "Barred owl");
    // With info to write, and with none: the file's own rating, keywords
    // and person go either way, and another program's settings stay.
    for info in [titled, Info::default()] {
        let packet = rated_copy(gallery, info);
        assert!(!packet.contains("Rating"), "{packet}");
        assert!(!packet.contains("peacock") && !packet.contains("Grace"));
        assert!(packet.contains("crs:Exposure2012=\"+0.35\""));
    }
    // A keyword field of the owner's is still written.
    let mut birds = Info::default();
    birds.add(Prop::Subject, "birds");
    let packet = rated_copy(gallery, birds);
    assert!(packet.contains("birds") && !packet.contains("peacock"));
    // Every part ticked: what the album does not hold stays the file's.
    let packet = rated_copy(AlbumInfo::ALL, Info::default());
    assert!(packet.contains("xmp:Rating=\"0\"") && packet.contains("peacock"));
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_copy_is_written_under_a_part_name_that_never_stays() {
    let s = Setup::new();
    let jpeg = encode::jpeg(&noise(40, 30), 90, &camera());
    // Exact, changed, and one that fails.
    let good = s.photo("a.jpg", "jpeg", &jpeg);
    let bad = s.photo("b.jpg", "jpeg", b"not a picture");
    for mode in [CopyMode::Original, CopyMode::Changed] {
        let opts = CopyOptions {
            resize: true,
            long_edge: 20,
            ..s.opts(mode)
        };
        run(&[good.clone(), bad.clone()], &opts);
    }
    let names = names_in(&s.out());
    assert!(names.iter().all(|n| !n.ends_with(PART)), "{names:?}");
    assert!(names.contains(&"a.jpg".to_owned()) && names.contains(&"a (2).jpg".to_owned()));
    // A `.part` left by another job holds its name: the copy takes the
    // next one and the `.part` is not touched.
    fs::write(s.out().join("a (3).jpg.part"), b"theirs").unwrap();
    assert_eq!(run(&[good], &s.opts(CopyMode::Original)).saved, 1);
    assert!(s.out().join("a (4).jpg").is_file() && !s.out().join("a (3).jpg").exists());
    assert_eq!(fs::read(s.out().join("a (3).jpg.part")).unwrap(), b"theirs");
}

#[test]
fn an_unticked_part_is_left_out_of_a_drawn_webp_copy() {
    // The Website gallery's path: the copy is drawn, made smaller and
    // written as a lossy WebP.
    let s = Setup::new();
    let png = metadata::png_with_xmp(encode::png_rgb(&noise(64, 48)), RATED);
    let mut item = s.photo("a.png", "png", &png);
    item.info.add(Prop::Subject, "birds");
    let opts = CopyOptions {
        album: AlbumInfo {
            star: false,
            people: false,
            keywords: false,
            ..AlbumInfo::ALL
        },
        format: CopyFormat::Webp,
        lossless: false,
        resize: true,
        long_edge: 32,
        ..s.opts(CopyMode::Changed)
    };
    assert_eq!(run(&[item], &opts).saved, 1);
    let copy = fs::read(s.out().join("a.webp")).unwrap();
    assert_eq!(size_of(&copy), (32, 24));
    let packet = String::from_utf8(xmp_of(&copy).unwrap()).unwrap();
    assert!(!packet.contains("Rating") && !packet.contains("peacock") && !packet.contains("Grace"));
    assert!(packet.contains("birds") && packet.contains("crs:Exposure2012"));
}

#[test]
fn unticked_parts_a_file_does_not_hold_leave_the_copy_exact() {
    let s = Setup::new();
    // THEIRS holds a title and a city, and none of what is unticked.
    let png = metadata::png_with_xmp(encode::png_rgb(&noise(8, 8)), THEIRS);
    let item = s.photo("a.png", "png", &png);
    let opts = CopyOptions {
        album: AlbumInfo {
            star: false,
            people: false,
            keywords: false,
            description: false,
            ..AlbumInfo::ALL
        },
        ..s.opts(CopyMode::Changed)
    };
    assert_eq!(run(&[item], &opts).saved, 1);
    assert_eq!(fs::read(s.out().join("a.png")).unwrap(), png);
}

#[test]
fn the_list_of_copies_is_written_last_and_only_for_a_finished_job() {
    let s = Setup::new();
    let jpeg = encode::jpeg(&noise(40, 30), 90, &camera());
    let a = s.photo("a.jpg", "jpeg", &jpeg);
    let b = s.photo("b.jpg", "jpeg", b"not a picture");
    let list = s.out().join(MANIFEST);
    // Not asked for: none.
    run(std::slice::from_ref(&a), &s.opts(CopyMode::Original));
    assert!(!list.exists());

    let opts = CopyOptions {
        manifest: true,
        preset: Some("Website gallery".into()),
        resize: true,
        long_edge: 20,
        ..s.opts(CopyMode::Changed)
    };
    let out = run(&[a.clone(), b], &opts);
    assert_eq!((out.saved, out.failed.len()), (1, 1));
    let v: serde_json::Value = serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
    assert_eq!(v["preset"], "Website gallery");
    assert_eq!(
        (v["count"].as_u64(), v["failed"].as_u64()),
        (Some(1), Some(1))
    );
    // Only this job's copy, by the name it got, with its size.
    let name = v["files"][0]["name"].as_str().unwrap();
    assert_eq!(name, "a (2).jpg");
    assert_eq!(
        v["files"][0]["bytes"].as_u64().unwrap(),
        fs::metadata(s.out().join(name)).unwrap().len()
    );
    assert!(v["made_by"].as_str().unwrap().starts_with("Owlbum "));
    assert!(names_in(&s.out()).iter().all(|n| !n.ends_with(PART)));

    // A job that is stopped takes the old list away and leaves none.
    let stop = AtomicBool::new(true);
    let out = save_copies(&[a], &opts, &stop, &|_| {}).unwrap();
    assert!(out.cancelled && !list.exists());
}

fn checked(name: &str, keywords: &[&str], dated: bool, (width, height): (u32, u32)) -> Checked {
    Checked {
        name: name.to_owned(),
        skipped: false,
        keywords: keywords.iter().map(|k| (*k).to_owned()).collect(),
        dated,
        width,
        height,
    }
}

#[test]
fn the_check_before_saving_lists_what_to_fix() {
    let s = Setup::new();
    let photos = [
        checked("owl.jpg", &["Birds", "owl"], true, (6000, 4000)),
        checked("snake.jpg", &["garter snake"], true, (1616, 1080)),
        checked("moon.jpg", &[], false, (2372, 1483)),
        Checked {
            skipped: true,
            ..checked("clip.mp4", &[], false, (640, 480))
        },
    ];
    let gallery = CopyOptions {
        need_keywords: vec!["birds".into(), " Sky ".into()],
        check: true,
        resize: true,
        long_edge: 2560,
        ..s.opts(CopyMode::Changed)
    };
    fs::create_dir_all(s.out()).unwrap();
    fs::write(s.out().join("owl.webp.part"), b"").unwrap();
    let found = check(&photos, &gallery);
    assert_eq!(found.no_keyword, ["snake.jpg", "moon.jpg"]);
    assert_eq!(found.no_date, ["moon.jpg"]);
    let small: Vec<&str> = found.small.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(small, ["snake.jpg", "moon.jpg"]);
    assert_eq!((found.small[0].width, found.small[0].height), (1616, 1080));
    assert_eq!(found.parts, ["owl.webp.part"]);
    assert!(!found.is_clear());

    // Only the keywords: no dates, sizes or part files.
    let only = check(
        &photos,
        &CopyOptions {
            check: false,
            ..gallery.clone()
        },
    );
    assert_eq!(only.no_keyword.len(), 2);
    assert!(only.no_date.is_empty() && only.small.is_empty() && only.parts.is_empty());
    // Not making them smaller: no photo is too small.
    let full = check(
        &photos,
        &CopyOptions {
            resize: false,
            ..gallery.clone()
        },
    );
    assert!(full.small.is_empty());
    // Exact copies, and no check asked for: nothing.
    let exact = CopyOptions {
        mode: CopyMode::Original,
        ..gallery.clone()
    };
    assert!(check(&photos, &exact).is_clear());
    assert!(check(&photos, &s.opts(CopyMode::Changed)).is_clear());

    // The list of keywords has its limits.
    let long = CopyOptions {
        need_keywords: vec!["x".repeat(NEED_CHARS + 1)],
        ..gallery.clone()
    };
    let blank = CopyOptions {
        need_keywords: vec![" ".into()],
        ..gallery.clone()
    };
    assert!(gallery.in_range() && !long.in_range() && !blank.in_range());
}

#[test]
fn a_looked_up_place_name_gives_way_to_the_files_own() {
    let s = Setup::new();
    // THEIRS says Paris; the lookup guessed a city and a country.
    let png = metadata::png_with_xmp(encode::png_rgb(&noise(8, 8)), THEIRS);
    let mut item = s.photo("a.png", "png", &png);
    item.info.add(Prop::City, "Riley Park");
    item.info.add(Prop::Country, "Canada");
    item.info.soft = vec![Prop::City, Prop::Country];
    assert_eq!(run(&[item], &s.opts(CopyMode::Changed)).saved, 1);
    let back = xmp::read(&xmp_of(&fs::read(s.out().join("a.png")).unwrap()).unwrap());
    assert_eq!(back.text(Prop::City), Some("Paris"));
    assert_eq!(back.text(Prop::Country), Some("Canada"));
}

/// By hand: a Website gallery export of every photo of the album folder
/// named in `OWLBUM_ALBUM`, with the album's info as the app gathers it,
/// into `OWLBUM_OUT`. Run it on a copy of an album.
#[test]
#[ignore = "reads OWLBUM_ALBUM and writes into OWLBUM_OUT"]
fn website_gallery_of_an_album() {
    use crate::album::{Album, OpenOptions};
    use crate::info::travel;
    let root = PathBuf::from(std::env::var("OWLBUM_ALBUM").expect("OWLBUM_ALBUM"));
    let out = std::env::var("OWLBUM_OUT").expect("OWLBUM_OUT");
    let album = Album::open(&root, &OpenOptions::default()).unwrap();
    let opts = CopyOptions {
        folder: Some(out),
        preset: Some("Website gallery".into()),
        ..crate::files::presets::built_in().remove(0).options
    };
    let rows: Vec<(i64, String)> = album
        .db()
        .read(|conn| {
            let mut st = conn
                .prepare("SELECT id, rel_path FROM photos ORDER BY rel_path")
                .unwrap();
            let rows = st
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect::<Vec<_>>();
            Ok(rows)
        })
        .unwrap();
    let items: Vec<CopySource> = rows
        .iter()
        .map(|(id, rel)| CopySource {
            path: root.join(rel),
            name: rel.rsplit('/').next().unwrap_or(rel).to_owned(),
            id: *id,
            kind: MediaKind::Image,
            format: format_by_id("jpeg"),
            animated: false,
            edit: None,
            overrides: Vec::new(),
            info: travel::copy_info_of(&album, *id, opts.album_info()),
            place: None,
            title: travel::title_of(&album, *id),
        })
        .collect();
    let saved = run(&items, &opts);
    println!("saved {} failed {:?}", saved.saved, saved.failed);
}
