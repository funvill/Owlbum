//! XMP packets: what Owlbum writes into an exported copy or a sidecar
//! file, and what it reads back (docs/02-data.md, "Info that travels with
//! the files", issue 312).
//!
//! A packet that is already there belongs to someone else. It is never
//! rebuilt: [`build`] cuts the byte ranges of the properties Owlbum is
//! about to write (as an attribute or as an element of any top-level
//! `rdf:Description`) out of the packet's own text and puts one new
//! `rdf:Description` before `</rdf:RDF>`. Every other byte stays as it
//! was, so a property Owlbum does not know survives untouched.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use quick_xml::NsReader;
use quick_xml::escape::{escape, unescape};
use quick_xml::events::Event;
use quick_xml::name::{QName, ResolveResult};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
const IPTC_CORE: &str = "http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/";
const IPTC_EXT: &str = "http://iptc.org/std/Iptc4xmpExt/2008-02-29/";
const MWG_REGIONS: &str = "http://www.metadataworkinggroup.com/schemas/regions/";
const AREA: &str = "http://ns.adobe.com/xmp/sType/Area#";
const DIMENSIONS: &str = "http://ns.adobe.com/xap/1.0/sType/Dimensions#";
const EXIF: &str = "http://ns.adobe.com/exif/1.0/";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS: &str = "http://www.w3.org/2000/xmlns/";
/// Owlbum's own namespace, for fields with no standard property.
pub const OWLBUM: &str = "https://github.com/funvill/Owlbum/ns/1.0/";

/// The largest packet read: anything larger is taken to be damaged.
pub const MAX_PACKET: usize = 4 * 1024 * 1024;
/// Read stamps include the parser generation, so older albums see what a
/// newer parser understands once, without replaying their other fields.
/// Generation 2 added the places of named faces (issue 330).
pub(crate) const READ_STAMP: &str = "mwg2:";
/// The generation that read the names of MWG faces and not their places.
/// Its names are not read again: some may have been removed since.
pub(crate) const NAMES_STAMP: &str = "mwg1:";

/// A property Owlbum reads and writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Prop {
    /// `dc:title`.
    Title,
    /// `dc:description`.
    Description,
    /// `dc:subject`: keywords.
    Subject,
    /// `dc:creator`.
    Creator,
    /// `dc:rights`.
    Rights,
    /// `photoshop:Headline`.
    Headline,
    /// `Iptc4xmpCore:Location`.
    Location,
    /// `photoshop:City`.
    City,
    /// `photoshop:State`.
    State,
    /// `photoshop:Country`.
    Country,
    /// `Iptc4xmpCore:AltTextAccessibility`.
    AltText,
    /// `Iptc4xmpExt:PersonInImage`.
    People,
    /// `xmp:Rating`.
    Rating,
    /// `photoshop:DateCreated`: when the photo was taken, as
    /// `YYYY-MM-DDTHH:MM:SS`.
    DateCreated,
    /// `exif:GPSLatitude`.
    GpsLat,
    /// `exif:GPSLongitude`.
    GpsLon,
    /// `owlbum:Fields`: name and value pairs ([`Info::fields`]).
    Fields,
}

/// How a property holds its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Text,
    /// A language alternative with one `x-default` item.
    Alt,
    Bag,
    Seq,
    /// A bag of name and value structures.
    Pairs,
}

impl Prop {
    /// Every property, in the order they are written.
    pub const ALL: [Prop; 17] = [
        Prop::Title,
        Prop::Description,
        Prop::Subject,
        Prop::Creator,
        Prop::Rights,
        Prop::Headline,
        Prop::Location,
        Prop::City,
        Prop::State,
        Prop::Country,
        Prop::AltText,
        Prop::People,
        Prop::Rating,
        Prop::DateCreated,
        Prop::GpsLat,
        Prop::GpsLon,
        Prop::Fields,
    ];

    /// The properties that say where a photo was taken.
    pub const PLACE: [Prop; 6] = [
        Prop::Location,
        Prop::City,
        Prop::State,
        Prop::Country,
        Prop::GpsLat,
        Prop::GpsLon,
    ];

    /// Namespace, the prefix Owlbum writes, local name and form.
    fn spec(self) -> (&'static str, &'static str, &'static str, Form) {
        match self {
            Prop::Title => (DC, "dc", "title", Form::Alt),
            Prop::Description => (DC, "dc", "description", Form::Alt),
            Prop::Subject => (DC, "dc", "subject", Form::Bag),
            Prop::Creator => (DC, "dc", "creator", Form::Seq),
            Prop::Rights => (DC, "dc", "rights", Form::Alt),
            Prop::Headline => (PHOTOSHOP, "photoshop", "Headline", Form::Text),
            Prop::Location => (IPTC_CORE, "Iptc4xmpCore", "Location", Form::Text),
            Prop::City => (PHOTOSHOP, "photoshop", "City", Form::Text),
            Prop::State => (PHOTOSHOP, "photoshop", "State", Form::Text),
            Prop::Country => (PHOTOSHOP, "photoshop", "Country", Form::Text),
            Prop::AltText => (IPTC_CORE, "Iptc4xmpCore", "AltTextAccessibility", Form::Alt),
            Prop::People => (IPTC_EXT, "Iptc4xmpExt", "PersonInImage", Form::Bag),
            Prop::Rating => (XMP, "xmp", "Rating", Form::Text),
            Prop::DateCreated => (PHOTOSHOP, "photoshop", "DateCreated", Form::Text),
            Prop::GpsLat => (EXIF, "exif", "GPSLatitude", Form::Text),
            Prop::GpsLon => (EXIF, "exif", "GPSLongitude", Form::Text),
            Prop::Fields => (OWLBUM, "owlbum", "Fields", Form::Pairs),
        }
    }

    /// True for a property that holds a list.
    pub fn is_list(self) -> bool {
        matches!(self.spec().3, Form::Bag | Form::Seq)
    }

    fn named(ns: &str, local: &str) -> Option<Prop> {
        Prop::ALL.into_iter().find(|p| {
            let (n, _, l, _) = p.spec();
            n == ns && l == local
        })
    }
}

/// True for a property, known to Owlbum or not, that says where a photo
/// was taken: what "Remove location only" takes out of a packet.
fn is_place(ns: &str, local: &str) -> bool {
    match ns {
        EXIF => local.starts_with("GPS"),
        PHOTOSHOP => matches!(local, "City" | "State" | "Country"),
        IPTC_CORE => matches!(local, "Location" | "CountryCode"),
        IPTC_EXT => matches!(local, "LocationCreated" | "LocationShown" | "Sublocation"),
        _ => false,
    }
}

const AUX: &str = "http://ns.adobe.com/exif/1.0/aux/";
const EXIF_EX: &str = "http://cipa.jp/exif/1.0/";

/// True for a property that names the camera's owner or one piece of
/// equipment: what "Remove private camera details" takes out (issue 313).
fn is_private(ns: &str, local: &str) -> bool {
    match ns {
        AUX => matches!(local, "SerialNumber" | "LensSerialNumber" | "OwnerName"),
        EXIF_EX => matches!(
            local,
            "BodySerialNumber" | "LensSerialNumber" | "CameraOwnerName"
        ),
        _ => false,
    }
}

/// The values of a packet that Owlbum knows.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Info {
    /// A text property has one value; a list property has each item.
    pub props: BTreeMap<Prop, Vec<String>>,
    /// `owlbum:Fields`: a field's name and one of its values.
    pub fields: Vec<(String, String)>,
    /// Properties whose value here is a guess (a place name looked up
    /// from the position, issue 314): in a copy, a value the file's own
    /// packet has for one of them stays instead.
    pub soft: Vec<Prop>,
}

impl Info {
    /// True when nothing would be written.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.props.values().all(Vec::is_empty)
    }

    /// The first value of `prop`.
    pub fn text(&self, prop: Prop) -> Option<&str> {
        self.props.get(&prop)?.first().map(String::as_str)
    }

    /// Every value of `prop`.
    pub fn list(&self, prop: Prop) -> &[String] {
        self.props.get(&prop).map_or(&[], Vec::as_slice)
    }

    /// Adds `value` to `prop`, cleaned; a blank value or one already there
    /// is left out.
    pub fn add(&mut self, prop: Prop, value: &str) {
        let v = clean(value);
        if v.is_empty() {
            return;
        }
        let list = self.props.entry(prop).or_default();
        if !list.contains(&v) {
            list.push(v);
        }
    }

    /// The properties that hold a value.
    pub fn held(&self) -> Vec<Prop> {
        let mut out: Vec<Prop> = self
            .props
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(p, _)| *p)
            .collect();
        if !self.fields.is_empty() {
            out.push(Prop::Fields);
        }
        out
    }

    /// The place as latitude and longitude.
    pub fn gps(&self) -> Option<(f64, f64)> {
        let lat = gps_value(self.text(Prop::GpsLat)?)?;
        let lon = gps_value(self.text(Prop::GpsLon)?)?;
        ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
    }

    /// Sets the place.
    pub fn set_gps(&mut self, lat: f64, lon: f64) {
        self.props.insert(Prop::GpsLat, vec![gps_text(lat, true)]);
        self.props.insert(Prop::GpsLon, vec![gps_text(lon, false)]);
    }
}

/// A value without the characters XML 1.0 cannot hold, trimmed.
fn clean(value: &str) -> String {
    value
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || (c >= ' ' && c != '\u{fffe}' && c != '\u{ffff}'))
        .collect::<String>()
        .trim()
        .to_string()
}

/// A coordinate as XMP writes it: degrees, decimal minutes and the
/// hemisphere, `49,16.980000N`.
pub fn gps_text(value: f64, latitude: bool) -> String {
    let side = match (latitude, value < 0.0) {
        (true, false) => 'N',
        (true, true) => 'S',
        (false, false) => 'E',
        (false, true) => 'W',
    };
    let v = value.abs();
    let mut degrees = v.floor();
    let mut minutes = (v - degrees) * 60.0;
    if minutes >= 59.999_999_5 {
        degrees += 1.0;
        minutes = 0.0;
    }
    format!("{degrees:.0},{minutes:.6}{side}")
}

/// Reads `49,16.98N`, `49,16,58.8N` or a plain signed number.
pub fn gps_value(text: &str) -> Option<f64> {
    let t = text.trim();
    let last = t.chars().last()?;
    let (body, sign) = match last.to_ascii_uppercase() {
        'N' | 'E' => (&t[..t.len() - 1], 1.0),
        'S' | 'W' => (&t[..t.len() - 1], -1.0),
        _ => (t, 1.0),
    };
    let mut parts = body.split(',').map(|p| p.trim().parse::<f64>());
    let degrees = parts.next()?.ok()?;
    let minutes = parts.next().transpose().ok()?.unwrap_or(0.0);
    let seconds = parts.next().transpose().ok()?.unwrap_or(0.0);
    if parts.next().is_some() || !(0.0..60.0).contains(&minutes) || !(0.0..60.0).contains(&seconds)
    {
        return None;
    }
    let v = degrees.abs() + minutes / 60.0 + seconds / 3600.0;
    let sign = if degrees < 0.0 { -sign } else { sign };
    v.is_finite().then_some(v * sign)
}

// ---------------------------------------------------------------------------
// Reading a packet into a tree
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct Node {
    ns: String,
    local: String,
    attrs: Vec<Attr>,
    kids: Vec<Node>,
    /// The whole element in the packet's text.
    span: (usize, usize),
    /// What is between its start and end tags.
    inner: (usize, usize),
}

#[derive(Debug)]
struct Attr {
    ns: String,
    local: String,
    value: String,
    /// The attribute with the white space before it.
    span: (usize, usize),
}

impl Node {
    fn is(&self, ns: &str, local: &str) -> bool {
        self.ns == ns && self.local == local
    }

    fn kid(&self, ns: &str, local: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.is(ns, local))
    }

    fn attr(&self, ns: &str, local: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.ns == ns && a.local == local)
            .map(|a| a.value.as_str())
    }

    /// The text of an element with no child elements.
    fn text(&self, src: &str) -> Option<String> {
        if !self.kids.is_empty() {
            return None;
        }
        let raw = src.get(self.inner.0..self.inner.1)?;
        let v = clean(&unescape(raw).ok()?);
        (!v.is_empty()).then_some(v)
    }
}

fn bound(r: ResolveResult) -> String {
    match r {
        ResolveResult::Bound(ns) => ns.0.to_string(),
        _ => String::new(),
    }
}

/// The attributes of a start tag's text, each with its span in the tag.
fn raw_attrs(tag: &str) -> Vec<(usize, usize, &str, &str)> {
    let b = tag.as_bytes();
    let mut out = Vec::new();
    let mut i = 1;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'/' && b[i] != b'>' {
        i += 1;
    }
    loop {
        let from = i;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let key_at = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'/' | b'>') {
            i += 1;
        }
        let key_end = i;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if key_end == key_at || i >= b.len() || b[i] != b'=' {
            return out;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let Some(&quote) = b.get(i).filter(|q| matches!(q, b'"' | b'\'')) else {
            return out;
        };
        let value_at = i + 1;
        let Some(len) = b[value_at..].iter().position(|&c| c == quote) else {
            return out;
        };
        i = value_at + len + 1;
        out.push((
            from,
            i,
            &tag[key_at..key_end],
            &tag[value_at..value_at + len],
        ));
    }
}

fn node_of(r: &NsReader<&[u8]>, name: QName, src: &str, at: usize, end: usize) -> Node {
    let (ns, local) = r.resolver().resolve_element(name);
    let local = local.as_ref().to_string();
    let ns = bound(ns);
    let attrs = raw_attrs(&src[at..end])
        .into_iter()
        .map(|(from, to, key, raw)| {
            let (ns, local) = r.resolver().resolve_attribute(QName(key));
            Attr {
                ns: bound(ns),
                local: local.as_ref().to_string(),
                value: unescape(raw).map(|v| clean(&v)).unwrap_or_default(),
                span: (at + from, at + to),
            }
        })
        .collect();
    Node {
        ns,
        local,
        attrs,
        kids: Vec::new(),
        span: (at, end),
        inner: (end, end),
    }
}

/// The packet's elements. None for text that is not well-formed XML.
fn parse(src: &str) -> Option<Node> {
    let mut r = NsReader::from_str(src);
    let mut stack = vec![Node::default()];
    loop {
        let at = usize::try_from(r.buffer_position()).ok()?;
        let event = r.read_event().ok()?;
        let end = usize::try_from(r.buffer_position()).ok()?;
        match event {
            Event::Start(e) => stack.push(node_of(&r, e.name(), src, at, end)),
            Event::Empty(e) => {
                let node = node_of(&r, e.name(), src, at, end);
                stack.last_mut()?.kids.push(node);
            }
            Event::End(_) => {
                let mut node = stack.pop()?;
                node.inner.1 = at;
                node.span.1 = end;
                stack.last_mut()?.kids.push(node);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    (stack.len() == 1).then(|| stack.remove(0))
}

/// True for an attribute that is not a property: `rdf:about`, a namespace
/// declaration, or one with no namespace.
fn structural(a: &Attr) -> bool {
    (a.ns == RDF && a.local == "about") || a.ns.is_empty() || a.ns == XMLNS
}

/// The `rdf:RDF` element: the root, or inside `x:xmpmeta`.
fn rdf_of(root: &Node) -> Option<&Node> {
    root.kids
        .iter()
        .find(|k| k.is(RDF, "RDF"))
        .or_else(|| root.kids.iter().find_map(|k| k.kid(RDF, "RDF")))
}

fn descriptions(rdf: &Node) -> impl Iterator<Item = &Node> {
    rdf.kids.iter().filter(|k| k.is(RDF, "Description"))
}

fn packet_text(packet: &[u8]) -> Option<&str> {
    if packet.len() > MAX_PACKET {
        return None;
    }
    std::str::from_utf8(packet).ok()
}

/// The items of a property's `rdf:Alt`, `rdf:Bag` or `rdf:Seq`, or its
/// own text.
fn values_of(node: &Node, form: Form, src: &str) -> Vec<String> {
    let list = ["Alt", "Bag", "Seq"]
        .iter()
        .find_map(|kind| node.kid(RDF, kind));
    let Some(list) = list else {
        return node.text(src).into_iter().collect();
    };
    let items = list.kids.iter().filter(|k| k.is(RDF, "li"));
    if form == Form::Alt || form == Form::Text {
        // One value: the default language's, or the first.
        let items: Vec<&Node> = items.collect();
        let pick = items
            .iter()
            .find(|k| k.attr(XML, "lang") == Some("x-default"))
            .or(items.first());
        return pick.and_then(|k| k.text(src)).into_iter().collect();
    }
    items.filter_map(|k| k.text(src)).collect()
}

/// The name and value pairs of `owlbum:Fields`.
fn pairs_of(node: &Node, src: &str) -> Vec<(String, String)> {
    let Some(bag) = node.kid(RDF, "Bag") else {
        return Vec::new();
    };
    bag.kids
        .iter()
        .filter(|k| k.is(RDF, "li"))
        .filter_map(|li| {
            let holder = li.kid(RDF, "Description").unwrap_or(li);
            let part = |name: &str| {
                holder
                    .kid(OWLBUM, name)
                    .and_then(|k| k.text(src))
                    .or_else(|| holder.attr(OWLBUM, name).map(str::to_string))
            };
            Some((part("name")?, part("value")?))
        })
        .collect()
}

/// What `packet` holds of the properties Owlbum knows. A packet that
/// cannot be read holds nothing.
pub fn read(packet: &[u8]) -> Info {
    let mut info = Info::default();
    let Some(src) = packet_text(packet) else {
        return info;
    };
    let Some(root) = parse(src) else {
        return info;
    };
    let Some(rdf) = rdf_of(&root) else {
        return info;
    };
    for d in descriptions(rdf) {
        for a in &d.attrs {
            if let Some(p) = Prop::named(&a.ns, &a.local)
                && p != Prop::Fields
            {
                info.add(p, &a.value);
            }
        }
        for k in &d.kids {
            match Prop::named(&k.ns, &k.local) {
                Some(Prop::Fields) => info.fields.extend(pairs_of(k, src)),
                Some(p) => {
                    for v in values_of(k, p.spec().3, src) {
                        info.add(p, &v);
                    }
                }
                None if k.is(MWG_REGIONS, "Regions") => mwg_people(k, src, &mut info),
                None => {}
            }
        }
    }
    info
}

/// The node that holds a structure's fields: itself, or the explicit
/// `rdf:Description` inside it.
fn resource(node: &Node) -> &Node {
    node.kid(RDF, "Description").unwrap_or(node)
}

/// A field of a structure, written as an attribute or as an element.
fn field(node: &Node, ns: &str, name: &str, src: &str) -> Option<String> {
    node.attr(ns, name)
        .map(clean)
        .or_else(|| node.kid(ns, name).and_then(|n| n.text(src)))
}

/// The named Face regions of an `mwg-rs:Regions`. Only a Face region's Name
/// identifies a person: other region types can name pets, focus areas or
/// barcodes. Leave the region packet itself alone.
fn mwg_faces<'a>(regions: &'a Node, src: &'a str) -> impl Iterator<Item = (String, &'a Node)> {
    resource(regions)
        .kid(MWG_REGIONS, "RegionList")
        .and_then(|list| list.kid(RDF, "Bag"))
        .into_iter()
        .flat_map(|bag| bag.kids.iter().filter(|n| n.is(RDF, "li")))
        .map(resource)
        .filter(move |item| field(item, MWG_REGIONS, "Type", src).as_deref() == Some("Face"))
        .filter_map(move |item| {
            let name = field(item, MWG_REGIONS, "Name", src).filter(|n| !n.is_empty())?;
            Some((name, item))
        })
}

fn mwg_people(regions: &Node, src: &str, info: &mut Info) {
    for (name, _) in mwg_faces(regions, src) {
        info.add(Prop::People, &name);
    }
}

/// A named face of a packet: where it is in the picture **as stored**,
/// before its EXIF orientation is applied, as the MWG guidelines have it.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceArea {
    pub name: String,
    /// The middle of the face, as fractions of the stored picture.
    pub centre: (f64, f64),
    /// Its width and height, as the same fractions.
    pub size: (f64, f64),
    /// The stored picture's width and height when the face was placed.
    pub applied_to: (f64, f64),
}

/// The named faces in `packet` that say where they are. A face is left out
/// when a number is missing or is not one, when its area is not in
/// fractions, and when the packet does not say what size of picture it was
/// measured on.
pub fn faces(packet: &[u8]) -> Vec<FaceArea> {
    let mut out: Vec<FaceArea> = Vec::new();
    let Some((src, root)) = packet_text(packet).and_then(|s| Some((s, parse(s)?))) else {
        return out;
    };
    let Some(rdf) = rdf_of(&root) else {
        return out;
    };
    let number = |node: &Node, ns: &str, name: &str| {
        field(node, ns, name, src)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
    };
    let regions = descriptions(rdf)
        .flat_map(|d| d.kids.iter())
        .filter(|k| k.is(MWG_REGIONS, "Regions"));
    for regions in regions {
        let Some(applied_to) = resource(regions)
            .kid(MWG_REGIONS, "AppliedToDimensions")
            .map(resource)
            .and_then(|d| number(d, DIMENSIONS, "w").zip(number(d, DIMENSIONS, "h")))
            .filter(|(w, h)| *w > 0.0 && *h > 0.0)
        else {
            continue;
        };
        for (name, item) in mwg_faces(regions, src) {
            let Some(area) = item.kid(MWG_REGIONS, "Area").map(resource) else {
                continue;
            };
            if field(area, AREA, "unit", src).is_some_and(|u| u != "normalized") {
                continue;
            }
            let pair = |a, b| number(area, AREA, a).zip(number(area, AREA, b));
            let Some((centre, size)) = pair("x", "y").zip(pair("w", "h")) else {
                continue;
            };
            let face = FaceArea {
                name,
                centre,
                size,
                applied_to,
            };
            if !out.contains(&face) {
                out.push(face);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// How a new packet is wrapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrapper {
    /// `<?xpacket …?>`, for a packet inside a picture file.
    Embedded,
    /// An XML declaration, for a `.xmp` file.
    Sidecar,
}

/// One `rdf:Description` holding `info`.
fn description(info: &Info) -> String {
    let mut spaces: Vec<(&str, &str)> = Vec::new();
    let mut body = String::new();
    for prop in Prop::ALL {
        let (ns, prefix, local, form) = prop.spec();
        let values: Vec<String> = info.list(prop).iter().map(|v| clean(v)).collect();
        let values: Vec<&String> = values.iter().filter(|v| !v.is_empty()).collect();
        let name = format!("{prefix}:{local}");
        let before = body.len();
        match form {
            Form::Text => {
                if let Some(v) = values.first() {
                    let _ = writeln!(body, "   <{name}>{}</{name}>", escape(v.as_str()));
                }
            }
            Form::Alt => {
                if !values.is_empty() {
                    let joined = values
                        .iter()
                        .map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join("\n\n");
                    let _ = writeln!(
                        body,
                        "   <{name}><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></{name}>",
                        escape(joined.as_str())
                    );
                }
            }
            Form::Bag | Form::Seq => {
                if !values.is_empty() {
                    let kind = if form == Form::Bag { "Bag" } else { "Seq" };
                    let _ = write!(body, "   <{name}><rdf:{kind}>");
                    for v in &values {
                        let _ = write!(body, "<rdf:li>{}</rdf:li>", escape(v.as_str()));
                    }
                    let _ = writeln!(body, "</rdf:{kind}></{name}>");
                }
            }
            Form::Pairs => {
                let pairs: Vec<(String, String)> = info
                    .fields
                    .iter()
                    .map(|(n, v)| (clean(n), clean(v)))
                    .filter(|(n, v)| !n.is_empty() && !v.is_empty())
                    .collect();
                if !pairs.is_empty() {
                    let _ = write!(body, "   <{name}><rdf:Bag>");
                    for (n, v) in &pairs {
                        let _ = write!(
                            body,
                            "<rdf:li rdf:parseType=\"Resource\"><owlbum:name>{}</owlbum:name><owlbum:value>{}</owlbum:value></rdf:li>",
                            escape(n.as_str()),
                            escape(v.as_str())
                        );
                    }
                    let _ = writeln!(body, "</rdf:Bag></{name}>");
                }
            }
        }
        if body.len() > before && !spaces.iter().any(|(p, _)| *p == prefix) {
            spaces.push((prefix, ns));
        }
    }
    if body.is_empty() {
        return String::new();
    }
    let mut out = format!("  <rdf:Description rdf:about=\"\" xmlns:rdf=\"{RDF}\"");
    for (prefix, ns) in spaces {
        let _ = write!(out, " xmlns:{prefix}=\"{ns}\"");
    }
    out.push_str(">\n");
    out.push_str(&body);
    out.push_str("  </rdf:Description>\n");
    out
}

/// A new packet holding `info`. None when there is nothing to write.
fn fresh(info: &Info, wrapper: Wrapper) -> Option<Vec<u8>> {
    let body = description(info);
    if body.is_empty() {
        return None;
    }
    let (head, tail) = match wrapper {
        Wrapper::Embedded => (
            "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n",
            "<?xpacket end=\"w\"?>",
        ),
        Wrapper::Sidecar => ("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n", ""),
    };
    Some(
        format!(
            "{head}<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Owlbum\">\n <rdf:RDF xmlns:rdf=\"{RDF}\">\n{body} </rdf:RDF>\n</x:xmpmeta>\n{tail}"
        )
        .into_bytes(),
    )
}

/// `src` without every top-level property `drop` names, and with `add`
/// before `</rdf:RDF>`. None when `src` is not a packet Owlbum can change.
fn changed(src: &str, drop: &dyn Fn(&str, &str) -> bool, add: &str) -> Option<String> {
    let root = parse(src)?;
    let rdf = rdf_of(&root)?;
    if rdf.inner.0 == rdf.inner.1 && rdf.span.1 == rdf.inner.1 {
        return None; // `<rdf:RDF/>`: no end tag to write before.
    }
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    for d in descriptions(rdf) {
        let attrs: Vec<&Attr> = d.attrs.iter().filter(|a| drop(&a.ns, &a.local)).collect();
        let kids: Vec<&Node> = d.kids.iter().filter(|k| drop(&k.ns, &k.local)).collect();
        let emptied = (!attrs.is_empty() || !kids.is_empty())
            && kids.len() == d.kids.len()
            && d.attrs
                .iter()
                .all(|a| structural(a) || drop(&a.ns, &a.local));
        if emptied {
            // Nothing is left in it: the whole element goes, with the
            // line it stood on.
            let bytes = src.as_bytes();
            let mut from = d.span.0;
            while from > 0 && matches!(bytes[from - 1], b' ' | b'\t') {
                from -= 1;
            }
            let mut to = d.span.1;
            if bytes.get(to) == Some(&b'\r') {
                to += 1;
            }
            if bytes.get(to) == Some(&b'\n') {
                to += 1;
            }
            cuts.push((from, to));
        } else {
            cuts.extend(attrs.iter().map(|a| a.span));
            cuts.extend(kids.iter().map(|k| k.span));
        }
    }
    cuts.sort_unstable();
    let insert_at = rdf.inner.1;
    let mut out = String::with_capacity(src.len() + add.len());
    let mut at = 0;
    for (from, to) in cuts {
        if from < at || to > insert_at {
            return None;
        }
        out.push_str(src.get(at..from)?);
        at = to;
    }
    out.push_str(src.get(at..insert_at)?);
    if !add.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(add);
    }
    out.push_str(src.get(insert_at..)?);
    Some(out)
}

/// The packet to write: `existing` with the properties `owned` replaced
/// by `info`'s values, every other byte kept.
///
/// With no `existing` packet a new one is made, or None when `info` is
/// empty. An `existing` packet that cannot be read gives `Err(())`: the
/// caller decides whether to write a new one over it.
#[allow(clippy::result_unit_err)]
pub fn build(
    existing: Option<&[u8]>,
    owned: &[Prop],
    info: &Info,
    wrapper: Wrapper,
) -> Result<Option<Vec<u8>>, ()> {
    let Some(old) = existing else {
        return Ok(fresh(info, wrapper));
    };
    let src = packet_text(old).ok_or(())?;
    let drop = |ns: &str, local: &str| Prop::named(ns, local).is_some_and(|p| owned.contains(&p));
    changed(src, &drop, &description(info))
        .map(|s| Some(s.into_bytes()))
        .ok_or(())
}

/// A new packet with only `info`, for when the old one cannot be kept.
pub fn alone(info: &Info, wrapper: Wrapper) -> Option<Vec<u8>> {
    fresh(info, wrapper)
}

/// `packet` without the properties that say where the photo was taken.
/// None when the packet cannot be changed: it is then left out whole.
pub fn without_place(packet: &[u8]) -> Option<Vec<u8>> {
    let src = packet_text(packet)?;
    changed(src, &is_place, "").map(String::into_bytes)
}

/// `packet` without the serial numbers and the owner's name. None when
/// the packet cannot be changed.
pub fn without_private(packet: &[u8]) -> Option<Vec<u8>> {
    let src = packet_text(packet)?;
    changed(src, &is_private, "").map(String::into_bytes)
}

/// True when `packet` holds no property at all: every top-level
/// `rdf:Description` has only `rdf:about` and namespace declarations.
/// A packet that cannot be read is not bare.
pub fn is_bare(packet: &[u8]) -> bool {
    let Some(root) = packet_text(packet).and_then(parse) else {
        return false;
    };
    let Some(rdf) = rdf_of(&root) else {
        return false;
    };
    rdf.kids
        .iter()
        .all(|k| k.is(RDF, "Description") && k.kids.is_empty() && k.attrs.iter().all(structural))
}

#[cfg(test)]
mod tests;
