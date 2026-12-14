use super::*;

#[test]
fn mwg_face_names_join_people_in_both_rdf_structure_forms() {
    let packet = include_str!("fixtures/mwg-regions.xmp");
    let info = read(packet.as_bytes());
    assert_eq!(info.list(Prop::People), ["Ada", "Bo & Jo", "Chloë"]);
    let wrapped = packet
        .replace(
            "<r:Regions rdf:parseType=\"Resource\">",
            "<r:Regions><rdf:Description>",
        )
        .replace("</r:Regions>", "</rdf:Description></r:Regions>");
    assert_eq!(
        read(wrapped.as_bytes()).list(Prop::People),
        info.list(Prop::People)
    );
    // An unrelated property with the same local names is not a face schema.
    let wrong = packet.replace(MWG_REGIONS, "https://example.com/not-mwg/");
    assert_eq!(read(wrong.as_bytes()).list(Prop::People), ["Ada"]);
}

#[test]
fn writing_people_preserves_the_original_mwg_region_bytes() {
    let original = include_str!("fixtures/mwg-regions.xmp");
    let info = info(&[(Prop::People, "Mine")]);
    let written = build(
        Some(original.as_bytes()),
        &[Prop::People],
        &info,
        Wrapper::Sidecar,
    )
    .unwrap()
    .unwrap();
    let written = String::from_utf8(written).unwrap();
    let start = original.find("  <r:Regions").unwrap();
    let end = original.find("  </r:Regions>").unwrap() + "  </r:Regions>".len();
    assert!(written.contains(&original[start..end]));
}

const LIGHTROOM: &str = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 7.0">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
   xmp:Rating="3"
   crs:Exposure2012="+0.35"
   photoshop:City='Vancouver'>
   <dc:title>
    <rdf:Alt>
     <rdf:li xml:lang="fr">Hibou</rdf:li>
     <rdf:li xml:lang="x-default">Owl &amp; moon</rdf:li>
    </rdf:Alt>
   </dc:title>
   <dc:subject>
    <rdf:Bag>
     <rdf:li>owl</rdf:li>
     <rdf:li>night</rdf:li>
    </rdf:Bag>
   </dc:subject>
   <crs:ToneCurve><rdf:Seq><rdf:li>0, 0</rdf:li></rdf:Seq></crs:ToneCurve>
  </rdf:Description>
  <rdf:Description rdf:about="" xmlns:e="http://ns.adobe.com/exif/1.0/"
    e:GPSLatitude="49,16.98N" e:GPSLongitude="123,7.2W" e:GPSAltitude="70/1"/>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;

fn info(pairs: &[(Prop, &str)]) -> Info {
    let mut i = Info::default();
    for (p, v) in pairs {
        i.add(*p, v);
    }
    i
}

#[test]
fn reads_attributes_elements_and_any_prefix() {
    let i = read(LIGHTROOM.as_bytes());
    assert_eq!(i.text(Prop::Title), Some("Owl & moon"));
    assert_eq!(i.list(Prop::Subject), ["owl", "night"]);
    assert_eq!(i.text(Prop::Rating), Some("3"));
    assert_eq!(i.text(Prop::City), Some("Vancouver"));
    let (lat, lon) = i.gps().unwrap();
    assert!((lat - 49.283).abs() < 1e-9 && (lon + 123.12).abs() < 1e-9);
}

#[test]
fn a_packet_that_is_not_xml_holds_nothing() {
    assert!(read(b"<x:xmpmeta><rdf:RDF>").is_empty());
    assert!(read(&[0xff, 0xfe, 0x00]).is_empty());
    assert!(read(b"").is_empty());
}

#[test]
fn a_new_packet_reads_back() {
    let mut i = info(&[
        (Prop::Title, "A <title> & \"more\""),
        (Prop::Description, "Line one\nLine two"),
        (Prop::Subject, "barred owl"),
        (Prop::Subject, "bird"),
        (Prop::People, "Ada"),
        (Prop::Rating, "5"),
        (Prop::Location, "Stanley Park"),
        (Prop::AltText, "An owl on a branch"),
    ]);
    i.set_gps(49.3017, -123.1417);
    i.fields.push(("Lens notes".into(), "rented".into()));
    for wrapper in [Wrapper::Embedded, Wrapper::Sidecar] {
        let packet = build(None, &Prop::ALL, &i, wrapper).unwrap().unwrap();
        let back = read(&packet);
        assert_eq!(back.fields, i.fields);
        assert_eq!(back.text(Prop::Title), i.text(Prop::Title));
        assert_eq!(back.list(Prop::Subject), i.list(Prop::Subject));
        assert_eq!(back.text(Prop::Description), Some("Line one\nLine two"));
        let (lat, lon) = back.gps().unwrap();
        assert!((lat - 49.3017).abs() < 1e-6 && (lon + 123.1417).abs() < 1e-6);
    }
    assert_eq!(
        build(None, &Prop::ALL, &Info::default(), Wrapper::Sidecar),
        Ok(None)
    );
}

#[test]
fn merging_keeps_every_byte_owlbum_does_not_own() {
    let i = info(&[(Prop::Title, "New title"), (Prop::Rating, "5")]);
    let out = build(
        Some(LIGHTROOM.as_bytes()),
        &[Prop::Title, Prop::Rating],
        &i,
        Wrapper::Embedded,
    )
    .unwrap()
    .unwrap();
    let text = String::from_utf8(out.clone()).unwrap();
    // The other app's properties are there exactly as they were.
    assert!(text.contains("crs:Exposure2012=\"+0.35\""));
    assert!(
        text.contains("<crs:ToneCurve><rdf:Seq><rdf:li>0, 0</rdf:li></rdf:Seq></crs:ToneCurve>")
    );
    assert!(text.contains("photoshop:City='Vancouver'"));
    assert!(text.contains("e:GPSAltitude=\"70/1\""));
    assert!(text.starts_with("<?xpacket begin=\"\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>"));
    assert!(text.ends_with("<?xpacket end=\"w\"?>"));
    // The owned ones are replaced, not doubled.
    assert!(!text.contains("Hibou") && !text.contains("xmp:Rating=\"3\""));
    let back = read(&out);
    assert_eq!(back.text(Prop::Title), Some("New title"));
    assert_eq!(back.text(Prop::Rating), Some("5"));
    assert_eq!(back.list(Prop::Subject), ["owl", "night"]);
}

#[test]
fn an_owned_property_with_no_value_is_taken_out() {
    let out = build(
        Some(LIGHTROOM.as_bytes()),
        &Prop::ALL,
        &Info::default(),
        Wrapper::Sidecar,
    )
    .unwrap()
    .unwrap();
    let back = read(&out);
    assert!(back.is_empty(), "{back:?}");
    assert!(String::from_utf8(out).unwrap().contains("crs:Exposure2012"));
}

#[test]
fn merging_twice_changes_nothing_more() {
    let i = info(&[(Prop::Title, "T"), (Prop::Subject, "a")]);
    let once = build(Some(LIGHTROOM.as_bytes()), &Prop::ALL, &i, Wrapper::Sidecar)
        .unwrap()
        .unwrap();
    let twice = build(Some(&once), &Prop::ALL, &i, Wrapper::Sidecar)
        .unwrap()
        .unwrap();
    assert_eq!(read(&once), read(&twice));
    assert_eq!(once.len(), twice.len());
}

#[test]
fn a_packet_that_cannot_be_read_is_not_merged() {
    let i = info(&[(Prop::Title, "T")]);
    assert_eq!(
        build(Some(b"<broken"), &Prop::ALL, &i, Wrapper::Sidecar),
        Err(())
    );
    assert_eq!(
        build(Some(b"<a/>"), &Prop::ALL, &i, Wrapper::Sidecar),
        Err(())
    );
    assert!(alone(&i, Wrapper::Sidecar).is_some());
}

#[test]
fn without_place_takes_out_only_the_place() {
    let out = without_place(LIGHTROOM.as_bytes()).unwrap();
    let text = String::from_utf8(out.clone()).unwrap();
    assert!(!text.contains("GPS") && !text.contains("Vancouver"));
    let back = read(&out);
    assert_eq!(back.text(Prop::Title), Some("Owl & moon"));
    assert_eq!(back.gps(), None);
    assert!(without_place(b"not xml <").is_none());
}

#[test]
fn bare_packets() {
    let i = info(&[(Prop::Title, "T")]);
    let made = build(None, &Prop::ALL, &i, Wrapper::Sidecar)
        .unwrap()
        .unwrap();
    assert!(!is_bare(&made));
    let emptied = build(Some(&made), &Prop::ALL, &Info::default(), Wrapper::Sidecar)
        .unwrap()
        .unwrap();
    assert!(is_bare(&emptied), "{}", String::from_utf8_lossy(&emptied));
    assert!(!is_bare(LIGHTROOM.as_bytes()));
    assert!(!is_bare(b"junk"));
}

#[test]
fn gps_text_round_trips() {
    for v in [0.0, 49.283, -123.12, 89.999_999_99, -0.5] {
        let t = gps_text(v, true);
        assert!((gps_value(&t).unwrap() - v).abs() < 1e-6, "{t}");
    }
    assert_eq!(gps_text(-123.5, false), "123,30.000000W");
    assert_eq!(
        gps_value("49,16,58.8N").map(|v| (v * 1e4).round()),
        Some(492_830.0)
    );
    assert_eq!(gps_value("x"), None);
    assert_eq!(gps_value("49,61N"), None);
}

#[test]
fn control_characters_are_left_out() {
    let i = info(&[(Prop::Title, "a\u{1}b\u{0}c")]);
    let packet = build(None, &Prop::ALL, &i, Wrapper::Sidecar)
        .unwrap()
        .unwrap();
    assert_eq!(read(&packet).text(Prop::Title), Some("abc"));
}

/// By hand: `OWLBUM_IN=<a .xmp file another program wrote>` prints what
/// Owlbum reads from it, to compare with that program.
#[test]
#[ignore = "reads a file named in OWLBUM_IN"]
fn read_for_another_writer() {
    let Ok(path) = std::env::var("OWLBUM_IN") else {
        return;
    };
    let found = read(&std::fs::read(path).unwrap());
    for p in Prop::ALL {
        if p != Prop::Fields && !found.list(p).is_empty() {
            println!("{p:?}: {:?}", found.list(p));
        }
    }
    println!("gps: {:?}", found.gps());
}

#[test]
fn mwg_faces_say_where_they_are_in_every_rdf_form() {
    let packet = include_str!("fixtures/mwg-regions.xmp");
    let all = faces(packet.as_bytes());
    let names: Vec<&str> = all.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Ada", "Bo & Jo", "Chloë"]);
    assert_eq!(
        all[0],
        FaceArea {
            name: "Ada".into(),
            centre: (0.2, 0.3),
            size: (0.1, 0.2),
            applied_to: (4000.0, 3000.0),
        }
    );
    let long = packet
        .replace(
            "<r:AppliedToDimensions d:w=\"4000\" d:h=\"3000\" d:unit=\"pixel\"/>",
            "<r:AppliedToDimensions rdf:parseType=\"Resource\"><d:w>4000</d:w><d:h>3000</d:h></r:AppliedToDimensions>",
        )
        .replace(
            "<r:Area a:x=\"0.2\" a:y=\"0.3\" a:w=\"0.1\" a:h=\"0.2\" a:unit=\"normalized\"/>",
            "<r:Area><rdf:Description><a:x>0.2</a:x><a:y>0.3</a:y><a:w>0.1</a:w><a:h>0.2</a:h></rdf:Description></r:Area>",
        );
    assert_ne!(long, packet);
    assert_eq!(faces(long.as_bytes()), all);
    // Not measured on a known size, not in fractions, not a number.
    let no_size = packet.replace("d:w=", "d:other=");
    assert!(faces(no_size.as_bytes()).is_empty());
    let pixels = packet.replace("normalized", "pixel");
    assert!(faces(pixels.as_bytes()).is_empty());
    let nan = packet.replace("a:x=\"0.2\"", "a:x=\"NaN\"");
    assert_eq!(faces(nan.as_bytes()).len(), 2);
    // The names are read either way.
    assert_eq!(read(no_size.as_bytes()).list(Prop::People).len(), 3);
}
