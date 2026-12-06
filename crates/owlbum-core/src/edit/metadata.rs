//! The metadata an edited file keeps (docs/06-editing-and-file-actions.md,
//! "Output"): the original's EXIF block with Orientation 1, the new pixel
//! size and no embedded thumbnail, and its XMP packet as it is.
//!
//! Pure Rust, no extra crate (decided on #150): `little_exif`, named in the
//! architecture, could not drop the embedded thumbnail, and an EXIF block
//! is a small TIFF structure that this module rewrites in two ways.
//!
//! - **Kept in place** for a block that a JPEG, PNG or WebP carries. The
//!   original bytes stay where they are, so every value that lives at an
//!   offset (the maker note above all) still reads correctly; a new IFD 0
//!   and a new Exif IFD are appended, the header is pointed at the new IFD
//!   0, and IFD 1 (the thumbnail) is unlinked and its bytes are cleared.
//! - **Compact** for a TIFF-structured file (TIFF, DNG and the TIFF-based
//!   RAW formats), whose "EXIF" is the whole file. Only IFD 0's descriptive
//!   tags, the Exif IFD (without the maker note, whose offsets cannot be
//!   moved) and the GPS IFD are copied into a fresh block. A kept-in-place
//!   block too large for a JPEG segment is made compact too.
//!
//! Either way, the EXIF values typed in the details panel (issue 280) are
//! written over the file's: [`Kept::with_overrides`].

use std::fs;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use crate::xmp::{self, Info, Wrapper};

/// What an edited file keeps from its original.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The original's EXIF block (a TIFF structure, without `Exif\0\0`).
    exif: Option<Exif>,
    /// The original's XMP packet, unchanged.
    pub xmp: Option<Vec<u8>>,
    /// Tag values written over the original's (issue 280).
    overrides: Vec<TagOverride>,
    /// A packet with the album's info alone, for a file that cannot hold
    /// [`Kept::xmp`] (a JPEG segment is at most 64 KiB).
    xmp_alone: Option<Vec<u8>>,
    /// True once the album's info is in the packet ([`Kept::with_info`]).
    info_added: bool,
    /// The place set in the album, written over the block's GPS tags, as
    /// latitude and longitude in ten-millionths of a degree.
    place: Option<(i64, i64)>,
}

/// The IFD a tag of [`TagOverride`] sits in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagDir {
    /// IFD 0, EXIF's `Image` group.
    Main,
    /// The Exif IFD.
    Exif,
}

/// A value written over a tag, in the tag's own EXIF type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagValue {
    /// ASCII (type 2), ending in NUL. Text that is not ASCII is written as
    /// UTF-8, as most programs do.
    Ascii(String),
    /// UserComment: UNDEFINED, with the `ASCII` character code, or
    /// `UNICODE` and UTF-16 in the block's byte order.
    Comment(String),
    /// One SHORT.
    Short(u16),
    /// One RATIONAL.
    Rational(u32, u32),
    /// One SRATIONAL.
    SRational(i32, i32),
}

/// One tag's value typed in the album, written into a saved file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagOverride {
    pub dir: TagDir,
    pub tag: u16,
    pub value: TagValue,
}

impl TagValue {
    /// The entry's type, count and value bytes in byte order `o`.
    fn encode(&self, o: Order) -> Option<(u16, u32, Vec<u8>)> {
        let (kind, bytes) = match self {
            TagValue::Ascii(s) => {
                let mut b: Vec<u8> = s.bytes().filter(|&c| c != 0).collect();
                b.push(0);
                (2, b)
            }
            TagValue::Comment(s) => {
                let mut b = Vec::with_capacity(8 + s.len() * 2);
                if s.is_ascii() {
                    b.extend(b"ASCII\0\0\0");
                    b.extend(s.bytes());
                } else {
                    b.extend(b"UNICODE\0");
                    for u in s.encode_utf16() {
                        b.extend(o.put16(u));
                    }
                }
                (7, b)
            }
            TagValue::Short(v) => (SHORT, o.put16(*v).to_vec()),
            TagValue::Rational(n, d) => (5, [o.put32(*n), o.put32(*d)].concat()),
            TagValue::SRational(n, d) => (
                10,
                [o.put32(n.cast_unsigned()), o.put32(d.cast_unsigned())].concat(),
            ),
        };
        let count = match kind {
            SHORT | 5 | 10 => 1,
            _ => u32::try_from(bytes.len()).ok()?,
        };
        Some((kind, count, bytes))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Exif {
    /// A block carried by a JPEG, PNG or WebP: rewritten in place.
    Block(Vec<u8>),
    /// A block already made compact from a TIFF-structured file.
    Compact(Tree),
}

/// What the edit changed, for the EXIF rewrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Changes {
    /// The written picture's size.
    pub width: u32,
    pub height: u32,
    /// True when the pixels were converted to sRGB (a colour edit): the
    /// ColorSpace tag is set to sRGB.
    pub srgb: bool,
}

const TAG_IMAGE_WIDTH: u16 = 0x0100;
const TAG_IMAGE_LENGTH: u16 = 0x0101;
const TAG_ORIENTATION: u16 = 0x0112;
const TAG_XMP: u16 = 0x02bc;
const TAG_EXIF_IFD: u16 = 0x8769;
const TAG_GPS_IFD: u16 = 0x8825;
const TAG_MAKER_NOTE: u16 = 0x927c;
const TAG_COLOR_SPACE: u16 = 0xa001;
const TAG_PIXEL_X: u16 = 0xa002;
const TAG_PIXEL_Y: u16 = 0xa003;
const TAG_INTEROP_IFD: u16 = 0xa005;
const TAG_THUMB_OFFSET: u16 = 0x0201;
const TAG_THUMB_LENGTH: u16 = 0x0202;

const SHORT: u16 = 3;
const LONG: u16 = 4;

/// IFD 0 tags a compact block keeps: what describes the photo, not how a
/// TIFF file stores its pixels.
const IFD0_KEEP: [u16; 13] = [
    0x010e, // ImageDescription
    0x010f, // Make
    0x0110, // Model
    0x011a, // XResolution
    0x011b, // YResolution
    0x0128, // ResolutionUnit
    0x0131, // Software
    0x0132, // DateTime
    0x013b, // Artist
    0x0213, // YCbCrPositioning
    0x8298, // Copyright
    0x9c9b, // XPTitle
    0x9c9f, // XPSubject
];

/// The largest single value copied into a compact block.
const MAX_VALUE: usize = 64 * 1024;
/// The largest XMP packet read from a TIFF file's tag 700.
const MAX_XMP: usize = 4 * 1024 * 1024;
/// The most entries an IFD may have before it is taken to be damaged.
const MAX_ENTRIES: u16 = 1024;
/// The largest EXIF block a JPEG APP1 segment holds (with `Exif\0\0`).
pub const JPEG_EXIF_MAX: usize = 65533 - 6;
const XMP_JPEG_PREFIX: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const XMP_PNG_KEYWORD: &[u8] = b"XML:com.adobe.xmp";

/// Reads what an edited copy of `file` keeps. Never fails: a file whose
/// metadata cannot be read gives nothing to keep.
pub fn read(file: &Path) -> Kept {
    let Ok(mut f) = fs::File::open(file) else {
        return Kept::default();
    };
    let mut head = [0u8; 12];
    if f.read_exact(&mut head).is_err() {
        return Kept::default();
    }
    if head.starts_with(b"II") || head.starts_with(b"MM") {
        // TIFF, DNG and the TIFF-based RAW formats (whose magic number
        // differs, so it is not checked).
        let mut r = std::io::BufReader::new(f);
        return compact_from(&mut r).unwrap_or_default();
    }
    let is_jpeg = head.starts_with(&[0xff, 0xd8]);
    let is_png = head.starts_with(b"\x89PNG");
    let is_webp = head.starts_with(b"RIFF") && &head[8..12] == b"WEBP";
    if !(is_jpeg || is_png || is_webp) {
        return Kept::default();
    }
    drop(f);
    let Ok(bytes) = fs::read(file) else {
        return Kept::default();
    };
    let (exif, xmp) = if is_jpeg {
        jpeg_blocks(&bytes)
    } else if is_png {
        png_blocks(&bytes)
    } else {
        webp_blocks(&bytes)
    };
    Kept {
        exif: exif.filter(|b| is_tiff(b)).map(Exif::Block),
        xmp,
        ..Kept::default()
    }
}

/// True when Owlbum can carry `file`'s EXIF into a file it writes: a JPEG,
/// PNG or WebP, or a TIFF-structured file. Reads the first 12 bytes.
pub fn can_write_exif(file: &Path) -> bool {
    let mut head = [0u8; 12];
    let read = fs::File::open(file).and_then(|mut f| f.read_exact(&mut head));
    read.is_ok()
        && (head.starts_with(b"II")
            || head.starts_with(b"MM")
            || head.starts_with(&[0xff, 0xd8])
            || head.starts_with(b"\x89PNG")
            || (head.starts_with(b"RIFF") && &head[8..12] == b"WEBP"))
}

fn is_tiff(b: &[u8]) -> bool {
    b.len() >= 8 && (b.starts_with(b"II*\0") || b.starts_with(b"MM\0*"))
}

impl Kept {
    /// True when there is nothing to keep.
    pub fn is_empty(&self) -> bool {
        self.exif.is_none() && self.xmp.is_none()
    }

    /// The same metadata with `overrides` written over the EXIF block's
    /// values. An override only reaches a file that has an EXIF block.
    #[must_use]
    pub fn with_overrides(mut self, overrides: Vec<TagOverride>) -> Kept {
        self.overrides = overrides;
        self
    }

    /// The same metadata with the album's `info` in the XMP packet (issue
    /// 312): the properties `info` holds replace the file's own, and every
    /// other property of the file's packet stays. A packet that cannot be
    /// read is replaced by one with `info` alone.
    ///
    /// The properties in `left_out` are taken out of the file's packet
    /// when `info` does not hold them (issue 314): the parts of the
    /// album's info the owner unticked. Nothing changes when `info` is
    /// empty and the packet holds none of them.
    #[must_use]
    pub fn with_info(mut self, info: &Info, left_out: &[xmp::Prop]) -> Kept {
        // A guessed value gives way to the file's own.
        let mut firm = info.clone();
        if !info.soft.is_empty()
            && let Some(old) = self.xmp.as_deref()
        {
            let theirs = xmp::read(old);
            firm.props
                .retain(|p, _| !info.soft.contains(p) || theirs.text(*p).is_none());
        }
        let info = &firm;
        let mut owned = info.held();
        owned.extend(left_out.iter().filter(|p| !info.held().contains(p)));
        if info.is_empty() {
            let Some(old) = self.xmp.as_deref() else {
                return self;
            };
            if left_out.is_empty() {
                return self;
            }
            // A packet that cannot be read may hold what was to be left
            // out, so it goes.
            let packet = xmp::build(Some(old), &owned, info, Wrapper::Embedded).unwrap_or(None);
            if packet.as_deref() != Some(old) {
                self.xmp = packet;
                self.info_added = true;
            }
            return self;
        }
        let alone = xmp::alone(info, Wrapper::Embedded);
        self.xmp = match xmp::build(self.xmp.as_deref(), &owned, info, Wrapper::Embedded) {
            Ok(packet) => packet,
            Err(()) => alone.clone(),
        };
        self.xmp_alone = alone;
        self.info_added = true;
        self
    }

    /// True when the album's info was put in the packet.
    pub fn has_info(&self) -> bool {
        self.info_added
    }

    /// The packet for a file that holds at most `limit` bytes of XMP: the
    /// whole packet, or the album's info alone when that fits and the
    /// whole does not.
    pub fn xmp_within(&self, limit: usize) -> Option<&[u8]> {
        [self.xmp.as_deref(), self.xmp_alone.as_deref()]
            .into_iter()
            .flatten()
            .find(|x| x.len() <= limit)
    }

    /// The same metadata with the place set in the album written over
    /// the EXIF block's GPS position (issue 312), so a copy says where the
    /// album says the photo was taken. Only reaches a file that has an
    /// EXIF block; the XMP packet carries the place either way.
    #[must_use]
    pub fn with_place(mut self, place: Option<(f64, f64)>) -> Kept {
        self.place = place
            .filter(|(lat, lon)| (-90.0..=90.0).contains(lat) && (-180.0..=180.0).contains(lon))
            .map(|(lat, lon)| ((lat * 1e7).round() as i64, (lon * 1e7).round() as i64));
        self
    }

    /// True when an override or the album's place would change the EXIF
    /// block.
    pub fn has_overrides(&self) -> bool {
        self.exif.is_some() && (!self.overrides.is_empty() || self.place.is_some())
    }

    /// The original's block with only the overrides written, for a copy
    /// whose pixels are the original's: Orientation, the size tags and the
    /// embedded thumbnail stay. None unless the block came from a JPEG,
    /// PNG or WebP.
    pub fn exif_overridden(&self) -> Option<Vec<u8>> {
        match self.exif.as_ref()? {
            Exif::Block(block) => rewrite_in_place(block, None, &self.overrides, self.place),
            Exif::Compact(_) => None,
        }
    }

    /// The EXIF block for the edited file, rewritten for `changes`, at
    /// most `limit` bytes. None when the original has none, or when even a
    /// compact block does not fit.
    pub fn exif_for(&self, changes: Changes, limit: usize) -> Option<Vec<u8>> {
        match self.exif.as_ref()? {
            Exif::Block(block) => {
                if let Some(out) =
                    rewrite_in_place(block, Some(changes), &self.overrides, self.place)
                    && out.len() <= limit
                {
                    return Some(out);
                }
                let tree = compact_from(&mut Cursor::new(block))?.exif?;
                match tree {
                    Exif::Compact(t) => t
                        .write(changes, &self.overrides, self.place)
                        .filter(|b| b.len() <= limit),
                    Exif::Block(_) => None,
                }
            }
            Exif::Compact(t) => t
                .write(changes, &self.overrides, self.place)
                .filter(|b| b.len() <= limit),
        }
    }

    /// The same metadata with the place taken out, for a copy saved with
    /// "Remove location only" (docs/06, "Save copies"): the EXIF block is
    /// rebuilt compact without its GPS IFD (so the maker note goes too,
    /// and no GPS bytes are left behind unlinked), and the XMP packet
    /// loses the properties that name a place (GPS, Photoshop City, State
    /// and Country, IPTC Location). A packet that still names a place
    /// afterwards (one that cannot be read) is left out whole.
    #[must_use]
    pub fn without_location(&self) -> Kept {
        let exif = match &self.exif {
            Some(Exif::Block(block)) => compact_from(&mut Cursor::new(block)).and_then(|k| k.exif),
            other => other.clone(),
        };
        let exif = exif.map(|e| match e {
            Exif::Compact(mut tree) => {
                tree.gps.clear();
                Exif::Compact(tree)
            }
            block @ Exif::Block(_) => block,
        });
        Kept {
            exif,
            xmp: self
                .xmp
                .as_deref()
                .map(|x| xmp::without_place(x).unwrap_or_else(|| x.to_vec()))
                .filter(|x| !names_a_place(x)),
            // No override is a place: GPS tags are changed in the Place
            // section, never here.
            overrides: self.overrides.clone(),
            ..Kept::default()
        }
    }
}

/// Exif IFD tags that name the camera's owner or one piece of equipment.
const PRIVATE_TAGS: [u16; 3] = [
    0xa430, // CameraOwnerName
    0xa431, // BodySerialNumber
    0xa435, // LensSerialNumber
];

/// What an XMP packet uses for the same.
const XMP_PRIVATE: [&[u8]; 3] = [b"SerialNumber", b"OwnerName", b"CameraOwnerName"];

impl Kept {
    /// The same metadata without the private camera details (issue 313):
    /// the serial numbers of the camera and the lens, the owner's name and
    /// the maker note. The EXIF block is rebuilt compact, so none of their
    /// bytes are left behind unlinked, and the XMP packet loses the
    /// properties that say the same. A packet that still names one
    /// afterwards (one that cannot be read) is left out whole.
    #[must_use]
    pub fn without_private(mut self) -> Kept {
        let exif = match self.exif.take() {
            Some(Exif::Block(block)) => compact_from(&mut Cursor::new(&block)).and_then(|k| k.exif),
            other => other,
        };
        self.exif = exif.map(|e| match e {
            Exif::Compact(mut tree) => {
                tree.exif.retain(|e| !PRIVATE_TAGS.contains(&e.tag));
                Exif::Compact(tree)
            }
            block @ Exif::Block(_) => block,
        });
        self.xmp = self
            .xmp
            .take()
            .map(|x| xmp::without_private(&x).unwrap_or(x))
            .filter(|x| {
                !XMP_PRIVATE
                    .iter()
                    .any(|m| x.windows(m.len()).any(|w| w == *m))
            });
        self
    }
}

/// What an XMP packet uses to say where a photo was taken: GPS
/// properties, and the place fields of Photoshop and IPTC Core.
const XMP_PLACE: [&[u8]; 9] = [
    b"GPS",
    b"photoshop:City",
    b"photoshop:State",
    b"photoshop:Country",
    b"Iptc4xmpCore:Location",
    b"Iptc4xmpCore:CountryCode",
    b"Iptc4xmpExt:LocationCreated",
    b"Iptc4xmpExt:LocationShown",
    b"Iptc4xmpExt:Sublocation",
];

/// True when an XMP packet holds a place.
fn names_a_place(xmp: &[u8]) -> bool {
    XMP_PLACE
        .iter()
        .any(|m| xmp.windows(m.len()).any(|w| w == *m))
}

// ---------------------------------------------------------------------------
// Finding the blocks
// ---------------------------------------------------------------------------

/// The first EXIF block and XMP packet of a JPEG's APP1 segments.
fn jpeg_blocks(b: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let (mut exif, mut xmp) = (None, None);
    let mut at = 2;
    while at + 4 <= b.len() {
        if b[at] != 0xff {
            break;
        }
        let marker = b[at + 1];
        if marker == 0xff {
            at += 1; // a fill byte
            continue;
        }
        if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            at += 2;
            continue;
        }
        if marker == 0xda || marker == 0xd9 {
            break; // pixel data starts: no more metadata segments
        }
        let len = usize::from(u16::from_be_bytes([b[at + 2], b[at + 3]]));
        let Some(data) = b.get(at + 4..at + 2 + len) else {
            break;
        };
        if marker == 0xe1 {
            if exif.is_none()
                && let Some(rest) = data.strip_prefix(b"Exif\0\0")
            {
                exif = Some(rest.to_vec());
            } else if xmp.is_none()
                && let Some(rest) = data.strip_prefix(XMP_JPEG_PREFIX)
            {
                xmp = Some(rest.to_vec());
            }
        }
        at += 2 + len.max(2);
    }
    (exif, xmp)
}

/// A PNG's `eXIf` chunk and its XMP packet (an uncompressed `iTXt` chunk
/// with the keyword `XML:com.adobe.xmp`).
fn png_blocks(b: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let (mut exif, mut xmp) = (None, None);
    let mut at = 8;
    while at + 12 <= b.len() {
        let len = u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize;
        let kind = &b[at + 4..at + 8];
        let Some(data) = b.get(at + 8..at + 8 + len) else {
            break;
        };
        match kind {
            b"eXIf" if exif.is_none() => exif = Some(data.to_vec()),
            b"iTXt" if xmp.is_none() => xmp = png_xmp(data),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + len;
    }
    (exif, xmp)
}

fn png_xmp(data: &[u8]) -> Option<Vec<u8>> {
    let rest = data.strip_prefix(XMP_PNG_KEYWORD)?.strip_prefix(b"\0")?;
    // Compression flag and method: only an uncompressed packet is read.
    let (&flag, rest) = rest.split_first()?;
    if flag != 0 {
        return None;
    }
    let rest = &rest[1..];
    let lang_end = rest.iter().position(|&c| c == 0)?;
    let rest = &rest[lang_end + 1..];
    let key_end = rest.iter().position(|&c| c == 0)?;
    Some(rest[key_end + 1..].to_vec())
}

/// A WebP's `EXIF` and `XMP ` chunks.
fn webp_blocks(b: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let (mut exif, mut xmp) = (None, None);
    let mut at = 12;
    while at + 8 <= b.len() {
        let kind = &b[at..at + 4];
        let len = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
        let Some(data) = b.get(at + 8..at + 8 + len) else {
            break;
        };
        match kind {
            // Some writers keep the JPEG segment's `Exif\0\0` in the chunk.
            b"EXIF" => exif = Some(data.strip_prefix(b"Exif\0\0").unwrap_or(data).to_vec()),
            b"XMP " => xmp = Some(data.to_vec()),
            _ => {}
        }
        at += 8 + len + (len & 1);
    }
    (exif, xmp)
}

// ---------------------------------------------------------------------------
// Reading IFDs
// ---------------------------------------------------------------------------

/// One 12-byte IFD entry as stored: the value field holds the value when
/// it fits in 4 bytes, else its offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Raw {
    pub(super) tag: u16,
    pub(super) kind: u16,
    pub(super) count: u32,
    pub(super) field: [u8; 4],
}

impl Raw {
    fn size(&self) -> Option<usize> {
        let unit = match self.kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        (self.count as usize).checked_mul(unit)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Order {
    pub(super) le: bool,
}

impl Order {
    fn u16(self, b: [u8; 2]) -> u16 {
        if self.le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }
    }
    fn u32(self, b: [u8; 4]) -> u32 {
        if self.le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        }
    }
    pub(super) fn put16(self, v: u16) -> [u8; 2] {
        if self.le {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    }
    pub(super) fn put32(self, v: u32) -> [u8; 4] {
        if self.le {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    }
    /// A SHORT or LONG value, left-justified in a value field.
    pub(super) fn field(self, kind: u16, v: u32) -> [u8; 4] {
        if kind == SHORT {
            let s = self.put16(u16::try_from(v).unwrap_or(u16::MAX));
            [s[0], s[1], 0, 0]
        } else {
            self.put32(v)
        }
    }
}

pub(super) fn order_of<R: Read + Seek>(r: &mut R) -> Option<(Order, u32)> {
    let mut h = [0u8; 8];
    r.seek(SeekFrom::Start(0)).ok()?;
    r.read_exact(&mut h).ok()?;
    let o = match &h[..2] {
        b"II" => Order { le: true },
        b"MM" => Order { le: false },
        _ => return None,
    };
    Some((o, o.u32([h[4], h[5], h[6], h[7]])))
}

/// The entries of the IFD at `at` and the offset of the next IFD.
pub(super) fn read_ifd<R: Read + Seek>(r: &mut R, o: Order, at: u32) -> Option<(Vec<Raw>, u32)> {
    r.seek(SeekFrom::Start(u64::from(at))).ok()?;
    let mut n = [0u8; 2];
    r.read_exact(&mut n).ok()?;
    let n = o.u16(n);
    if n > MAX_ENTRIES {
        return None;
    }
    let mut buf = vec![0u8; usize::from(n) * 12 + 4];
    r.read_exact(&mut buf).ok()?;
    let entries = buf
        .as_chunks::<12>()
        .0
        .iter()
        .map(|e| Raw {
            tag: o.u16([e[0], e[1]]),
            kind: o.u16([e[2], e[3]]),
            count: o.u32([e[4], e[5], e[6], e[7]]),
            field: [e[8], e[9], e[10], e[11]],
        })
        .collect();
    let t = &buf[buf.len() - 4..];
    Some((entries, o.u32([t[0], t[1], t[2], t[3]])))
}

/// The bytes of an entry's value, at most `cap` long.
fn value_of<R: Read + Seek>(r: &mut R, o: Order, e: &Raw, cap: usize) -> Option<Vec<u8>> {
    let size = e.size()?;
    if size > cap {
        return None;
    }
    if size <= 4 {
        return Some(e.field[..size].to_vec());
    }
    r.seek(SeekFrom::Start(u64::from(o.u32(e.field)))).ok()?;
    let mut v = vec![0u8; size];
    r.read_exact(&mut v).ok()?;
    Some(v)
}

fn pointer(o: Order, entries: &[Raw], tag: u16) -> Option<u32> {
    entries
        .iter()
        .find(|e| e.tag == tag && (e.kind == LONG || e.kind == 13) && e.count == 1)
        .map(|e| o.u32(e.field))
}

// ---------------------------------------------------------------------------
// Kept in place
// ---------------------------------------------------------------------------

/// Sets (or adds) an entry, keeping the list sorted by tag as TIFF wants.
fn set(entries: &mut Vec<Raw>, o: Order, tag: u16, kind: u16, v: u32) {
    let e = Raw {
        tag,
        kind,
        count: 1,
        field: o.field(kind, v),
    };
    match entries.binary_search_by_key(&tag, |e| e.tag) {
        Ok(i) => entries[i] = e,
        Err(i) => entries.insert(i, e),
    }
}

/// Puts `e` in the sorted list, over an entry of the same tag.
pub(super) fn put(entries: &mut Vec<Raw>, e: Raw) {
    match entries.binary_search_by_key(&e.tag, |x| x.tag) {
        Ok(i) => entries[i] = e,
        Err(i) => entries.insert(i, e),
    }
}

/// Sets `tag` only when it is already there.
fn replace(entries: &mut [Raw], o: Order, tag: u16, v: u32) {
    if let Some(e) = entries.iter_mut().find(|e| e.tag == tag) {
        let kind = if e.kind == SHORT { SHORT } else { LONG };
        *e = Raw {
            tag,
            kind,
            count: 1,
            field: o.field(kind, v),
        };
    }
}

fn exif_changes(o: Order, exif: &mut Vec<Raw>, c: Changes) {
    set(exif, o, TAG_PIXEL_X, LONG, c.width);
    set(exif, o, TAG_PIXEL_Y, LONG, c.height);
    if c.srgb {
        set(exif, o, TAG_COLOR_SPACE, SHORT, 1);
    }
}

/// Appends an IFD of `entries` (each value field already final) to `out`,
/// at an even offset. Answers its offset.
pub(super) fn push_ifd(out: &mut Vec<u8>, o: Order, entries: &[Raw], next: u32) -> Option<u32> {
    if out.len() % 2 == 1 {
        out.push(0);
    }
    let at = u32::try_from(out.len()).ok()?;
    out.extend(o.put16(u16::try_from(entries.len()).ok()?));
    for e in entries {
        out.extend(o.put16(e.tag));
        out.extend(o.put16(e.kind));
        out.extend(o.put32(e.count));
        out.extend(e.field);
    }
    out.extend(o.put32(next));
    Some(at)
}

/// The block with a new IFD 0 and Exif IFD appended (see the module notes)
/// and the overrides' values. Without `c` (a copy of the same pixels) the
/// orientation, size tags and thumbnail are left as they are.
fn rewrite_in_place(
    block: &[u8],
    c: Option<Changes>,
    overrides: &[TagOverride],
    place: Option<(i64, i64)>,
) -> Option<Vec<u8>> {
    let mut r = Cursor::new(block);
    let (o, ifd0_at) = order_of(&mut r)?;
    let (mut ifd0, ifd1_at) = read_ifd(&mut r, o, ifd0_at)?;
    let exif_at = pointer(o, &ifd0, TAG_EXIF_IFD);
    let mut exif = match exif_at {
        Some(at) => read_ifd(&mut r, o, at)?.0,
        None => Vec::new(),
    };
    let mut out = block.to_vec();
    // The embedded thumbnail: cleared, or cut off when it ends the block.
    if c.is_some()
        && ifd1_at != 0
        && let Some((ifd1, _)) = read_ifd(&mut r, o, ifd1_at)
        && let (Some(off), Some(len)) = (
            ifd1.iter().find(|e| e.tag == TAG_THUMB_OFFSET),
            ifd1.iter().find(|e| e.tag == TAG_THUMB_LENGTH),
        )
    {
        let start = o.u32(off.field) as usize;
        let end = start.saturating_add(o.u32(len.field) as usize);
        if end == out.len() && start <= out.len() {
            out.truncate(start);
        } else if end <= out.len() {
            out[start..end].fill(0);
        }
    }
    ifd0.sort_by_key(|e| e.tag);
    exif.sort_by_key(|e| e.tag);
    if let Some(c) = c {
        set(&mut ifd0, o, TAG_ORIENTATION, SHORT, 1);
        replace(&mut ifd0, o, TAG_IMAGE_WIDTH, c.width);
        replace(&mut ifd0, o, TAG_IMAGE_LENGTH, c.height);
        exif_changes(o, &mut exif, c);
    }
    for ov in overrides {
        let (kind, count, bytes) = ov.value.encode(o)?;
        let field = if bytes.len() <= 4 {
            let mut f = [0u8; 4];
            f[..bytes.len()].copy_from_slice(&bytes);
            f
        } else {
            if out.len() % 2 == 1 {
                out.push(0);
            }
            let at = u32::try_from(out.len()).ok()?;
            out.extend(&bytes);
            o.put32(at)
        };
        let e = Raw {
            tag: ov.tag,
            kind,
            count,
            field,
        };
        match ov.dir {
            TagDir::Main => put(&mut ifd0, e),
            TagDir::Exif => put(&mut exif, e),
        }
    }
    if let Some(place) = place {
        // The album's place: the GPS IFD's own tags stay (the altitude and
        // the time), the position is replaced.
        let mut gps = match pointer(o, &ifd0, TAG_GPS_IFD) {
            Some(at) => read_ifd(&mut r, o, at).map(|x| x.0).unwrap_or_default(),
            None => Vec::new(),
        };
        gps.sort_by_key(|e| e.tag);
        for (tag, kind, count, bytes) in gps_position(o, place) {
            let field = if bytes.len() <= 4 {
                let mut f = [0u8; 4];
                f[..bytes.len()].copy_from_slice(&bytes);
                f
            } else {
                if out.len() % 2 == 1 {
                    out.push(0);
                }
                let at = u32::try_from(out.len()).ok()?;
                out.extend(&bytes);
                o.put32(at)
            };
            put(
                &mut gps,
                Raw {
                    tag,
                    kind,
                    count,
                    field,
                },
            );
        }
        let new_gps = push_ifd(&mut out, o, &gps, 0)?;
        set(&mut ifd0, o, TAG_GPS_IFD, LONG, new_gps);
    }
    // The thumbnail stays linked when the pixels do not change.
    let next = if c.is_some() { 0 } else { ifd1_at };
    let new_exif = push_ifd(&mut out, o, &exif, 0)?;
    set(&mut ifd0, o, TAG_EXIF_IFD, LONG, new_exif);
    let new_ifd0 = push_ifd(&mut out, o, &ifd0, next)?;
    out[4..8].copy_from_slice(&o.put32(new_ifd0));
    Some(out)
}

/// The GPS tags of a position: version, the two references and the two
/// coordinates as degrees, minutes and seconds to a ten-thousandth.
fn gps_position(o: Order, place: (i64, i64)) -> Vec<(u16, u16, u32, Vec<u8>)> {
    let dms = |v: i64| {
        // Ten-millionths of a degree to ten-thousandths of a second.
        let total = (v.unsigned_abs() * 36 + 5) / 10;
        let (deg, rest) = (total / 36_000_000, total % 36_000_000);
        let (min, sec) = (rest / 600_000, rest % 600_000);
        let part = |n: u64, d: u32| [o.put32(u32::try_from(n).unwrap_or(0)), o.put32(d)].concat();
        [part(deg, 1), part(min, 1), part(sec, 10_000)].concat()
    };
    let side = |v: i64, plus: u8, minus: u8| vec![if v < 0 { minus } else { plus }, 0];
    vec![
        (0, 1, 4, vec![2, 3, 0, 0]),
        (1, 2, 2, side(place.0, b'N', b'S')),
        (2, 5, 3, dms(place.0)),
        (3, 2, 2, side(place.1, b'E', b'W')),
        (4, 5, 3, dms(place.1)),
    ]
}

// ---------------------------------------------------------------------------
// Compact
// ---------------------------------------------------------------------------

/// One entry of a compact block with its value bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    tag: u16,
    kind: u16,
    count: u32,
    value: Vec<u8>,
}

/// The tags a compact block copies, values in the source's byte order.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Tree {
    order: Order,
    ifd0: Vec<Entry>,
    exif: Vec<Entry>,
    gps: Vec<Entry>,
}

fn entries<R: Read + Seek>(
    r: &mut R,
    o: Order,
    raw: &[Raw],
    keep: impl Fn(u16) -> bool,
) -> Vec<Entry> {
    let mut out: Vec<Entry> = raw
        .iter()
        .filter(|e| keep(e.tag))
        .filter_map(|e| {
            Some(Entry {
                tag: e.tag,
                kind: e.kind,
                count: e.count,
                value: value_of(r, o, e, MAX_VALUE)?,
            })
        })
        .collect();
    out.sort_by_key(|e| e.tag);
    out.dedup_by_key(|e| e.tag);
    out
}

/// Reads the tags a compact block keeps, and IFD 0's XMP (tag 700).
fn compact_from<R: Read + Seek>(r: &mut R) -> Option<Kept> {
    let (o, at) = order_of(r)?;
    let (ifd0, _) = read_ifd(r, o, at)?;
    let xmp = ifd0
        .iter()
        .find(|e| e.tag == TAG_XMP)
        .and_then(|e| value_of(r, o, e, MAX_XMP));
    let pointers = [TAG_EXIF_IFD, TAG_GPS_IFD, TAG_INTEROP_IFD];
    let exif = match pointer(o, &ifd0, TAG_EXIF_IFD).and_then(|p| read_ifd(r, o, p)) {
        Some((raw, _)) => entries(r, o, &raw, |t| {
            t != TAG_MAKER_NOTE && !pointers.contains(&t)
        }),
        None => Vec::new(),
    };
    let gps = match pointer(o, &ifd0, TAG_GPS_IFD).and_then(|p| read_ifd(r, o, p)) {
        Some((raw, _)) => entries(r, o, &raw, |_| true),
        None => Vec::new(),
    };
    let main = entries(r, o, &ifd0, |t| IFD0_KEEP.contains(&t));
    let tree = Tree {
        order: o,
        ifd0: main,
        exif,
        gps,
    };
    let empty = tree.ifd0.is_empty() && tree.exif.is_empty() && tree.gps.is_empty();
    Some(Kept {
        exif: (!empty).then_some(Exif::Compact(tree)),
        xmp,
        overrides: Vec::new(),
        ..Kept::default()
    })
}

impl Tree {
    /// A fresh block: header, IFD 0, Exif IFD, GPS IFD, each followed by
    /// its values, with the overrides' values written over the tree's.
    fn write(
        &self,
        c: Changes,
        overrides: &[TagOverride],
        place: Option<(i64, i64)>,
    ) -> Option<Vec<u8>> {
        let o = self.order;
        let mut out = Vec::new();
        out.extend(if o.le { b"II*\0" } else { b"MM\0*" });
        out.extend(o.put32(8));
        let entry = |tag, kind, v: u32| Entry {
            tag,
            kind,
            count: 1,
            value: o.field(kind, v)[..if kind == SHORT { 2 } else { 4 }].to_vec(),
        };
        let mut ifd0 = self.ifd0.clone();
        let mut exif = self.exif.clone();
        let upsert =
            |list: &mut Vec<Entry>, e: Entry| match list.binary_search_by_key(&e.tag, |x| x.tag) {
                Ok(i) => list[i] = e,
                Err(i) => list.insert(i, e),
            };
        upsert(&mut ifd0, entry(TAG_ORIENTATION, SHORT, 1));
        upsert(&mut exif, entry(TAG_PIXEL_X, LONG, c.width));
        upsert(&mut exif, entry(TAG_PIXEL_Y, LONG, c.height));
        if c.srgb {
            upsert(&mut exif, entry(TAG_COLOR_SPACE, SHORT, 1));
        }
        for ov in overrides {
            let (kind, count, value) = ov.value.encode(o)?;
            let e = Entry {
                tag: ov.tag,
                kind,
                count,
                value,
            };
            match ov.dir {
                TagDir::Main => upsert(&mut ifd0, e),
                TagDir::Exif => upsert(&mut exif, e),
            }
        }
        let mut gps = self.gps.clone();
        if let Some(place) = place {
            for (tag, kind, count, value) in gps_position(o, place) {
                upsert(
                    &mut gps,
                    Entry {
                        tag,
                        kind,
                        count,
                        value,
                    },
                );
            }
        }
        // Pointers are placeholders until the sub-IFDs are written.
        upsert(&mut ifd0, entry(TAG_EXIF_IFD, LONG, 0));
        if !gps.is_empty() {
            upsert(&mut ifd0, entry(TAG_GPS_IFD, LONG, 0));
        }
        let ifd0_fields = write_ifd(&mut out, o, &ifd0)?;
        let exif_at = write_ifd(&mut out, o, &exif)?.0;
        patch(
            &mut out,
            &ifd0,
            &ifd0_fields.1,
            TAG_EXIF_IFD,
            o.put32(exif_at),
        );
        if !gps.is_empty() {
            let gps_at = write_ifd(&mut out, o, &gps)?.0;
            patch(
                &mut out,
                &ifd0,
                &ifd0_fields.1,
                TAG_GPS_IFD,
                o.put32(gps_at),
            );
        }
        Some(out)
    }
}

fn patch(out: &mut [u8], list: &[Entry], fields: &[usize], tag: u16, v: [u8; 4]) {
    if let Some(i) = list.iter().position(|e| e.tag == tag) {
        out[fields[i]..fields[i] + 4].copy_from_slice(&v);
    }
}

/// Writes an IFD and its out-of-line values. Answers its offset and where
/// each entry's value field is, for pointers patched later.
fn write_ifd(out: &mut Vec<u8>, o: Order, list: &[Entry]) -> Option<(u32, Vec<usize>)> {
    if out.len() % 2 == 1 {
        out.push(0);
    }
    let at = out.len();
    let mut data_at = at + 2 + list.len() * 12 + 4;
    let mut data = Vec::new();
    let mut fields = Vec::with_capacity(list.len());
    out.extend(o.put16(u16::try_from(list.len()).ok()?));
    for e in list {
        out.extend(o.put16(e.tag));
        out.extend(o.put16(e.kind));
        out.extend(o.put32(e.count));
        fields.push(out.len());
        if e.value.len() <= 4 {
            let mut f = [0u8; 4];
            f[..e.value.len()].copy_from_slice(&e.value);
            out.extend(f);
        } else {
            out.extend(o.put32(u32::try_from(data_at).ok()?));
            data.extend_from_slice(&e.value);
            if e.value.len() % 2 == 1 {
                data.push(0);
            }
            data_at += e.value.len().div_ceil(2) * 2;
        }
    }
    out.extend(o.put32(0));
    out.extend(data);
    Some((u32::try_from(at).ok()?, fields))
}

// ---------------------------------------------------------------------------
// Writing into a PNG
// ---------------------------------------------------------------------------

/// CRC-32 as PNG uses it.
fn crc32(parts: &[&[u8]]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for part in parts {
        for &b in *part {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
    }
    !c
}

/// Inserts an uncompressed `iTXt` chunk holding `xmp` after a PNG's IHDR.
pub fn png_with_xmp(png: Vec<u8>, xmp: &[u8]) -> Vec<u8> {
    // Signature (8) and IHDR (4 length, 4 type, 13 data, 4 CRC).
    const AFTER_IHDR: usize = 33;
    if png.len() < AFTER_IHDR || &png[12..16] != b"IHDR" {
        return png;
    }
    let mut data = Vec::with_capacity(xmp.len() + 24);
    data.extend_from_slice(XMP_PNG_KEYWORD);
    data.extend_from_slice(&[0, 0, 0, 0, 0]); // NUL, no compression, method, no language, no keyword
    data.extend_from_slice(xmp);
    let Ok(len) = u32::try_from(data.len()) else {
        return png;
    };
    let mut out = Vec::with_capacity(png.len() + data.len() + 12);
    out.extend_from_slice(&png[..AFTER_IHDR]);
    out.extend(len.to_be_bytes());
    out.extend_from_slice(b"iTXt");
    out.extend_from_slice(&data);
    out.extend(crc32(&[b"iTXt", &data]).to_be_bytes());
    out.extend_from_slice(&png[AFTER_IHDR..]);
    out
}

/// `bytes` (a JPEG, PNG or WebP) with its EXIF block replaced by `block`,
/// every other byte as it was: how a copy of unchanged pixels gets the
/// typed EXIF values (issue 280). None when the file has no EXIF block to
/// replace or the block does not fit.
pub fn replace_exif(bytes: &[u8], block: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len() + block.len() + 16);
    if bytes.starts_with(&[0xff, 0xd8]) {
        let (at, len) = jpeg_exif_segment(bytes)?;
        let seg_len = u16::try_from(block.len() + 8).ok()?;
        out.extend_from_slice(&bytes[..at]);
        out.extend([0xff, 0xe1]);
        out.extend(seg_len.to_be_bytes());
        out.extend(b"Exif\0\0");
        out.extend_from_slice(block);
        out.extend_from_slice(&bytes[at + 2 + len..]);
    } else if bytes.starts_with(b"\x89PNG") {
        let (at, len) = chunk_at(bytes, 8, b"eXIf", false)?;
        let n = u32::try_from(block.len()).ok()?;
        out.extend_from_slice(&bytes[..at]);
        out.extend(n.to_be_bytes());
        out.extend(b"eXIf");
        out.extend_from_slice(block);
        out.extend(crc32(&[b"eXIf", block]).to_be_bytes());
        out.extend_from_slice(&bytes[at + 12 + len..]);
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        let (at, len) = chunk_at(bytes, 12, b"EXIF", true)?;
        let n = u32::try_from(block.len()).ok()?;
        out.extend_from_slice(&bytes[..at]);
        out.extend(b"EXIF");
        out.extend(n.to_le_bytes());
        out.extend_from_slice(block);
        if block.len() % 2 == 1 {
            out.push(0);
        }
        out.extend_from_slice(&bytes[at + 8 + len + (len & 1)..]);
        let riff = u32::try_from(out.len() - 8).ok()?;
        out[4..8].copy_from_slice(&riff.to_le_bytes());
    } else {
        return None;
    }
    Some(out)
}

/// A WebP file in the extended form from `coded`, the file an encoder made
/// with no metadata: the header (VP8X), the colour profile, the picture's
/// own chunks as they are, then EXIF and XMP (issue 313). None when
/// `coded` is not a WebP or is too large for the form.
pub fn webp_extended(
    coded: &[u8],
    (width, height): (u32, u32),
    icc: Option<&[u8]>,
    exif: Option<&[u8]>,
    xmp: Option<&[u8]>,
) -> Option<Vec<u8>> {
    if coded.len() < 20 || !coded.starts_with(b"RIFF") || &coded[8..12] != b"WEBP" {
        return None;
    }
    // The picture: every chunk but a header of the encoder's own.
    let mut picture: Vec<&[u8]> = Vec::new();
    let mut alpha = false;
    let mut at = 12;
    while at + 8 <= coded.len() {
        let len =
            usize::try_from(u32::from_le_bytes(coded[at + 4..at + 8].try_into().ok()?)).ok()?;
        let end = (at + 8 + len + (len & 1)).min(coded.len());
        match &coded[at..at + 4] {
            b"VP8X" => alpha |= coded.get(at + 8).is_some_and(|f| f & 0x10 != 0),
            b"ICCP" | b"EXIF" | b"XMP " => {}
            id => {
                alpha |= id == b"ALPH";
                picture.push(&coded[at..end]);
            }
        }
        at = end;
    }
    if picture.is_empty() || width == 0 || height == 0 || width > 1 << 24 || height > 1 << 24 {
        return None;
    }
    let mut flags = 0u8;
    for (part, bit) in [(icc, 0x20), (exif, 0x08), (xmp, 0x04)] {
        if part.is_some() {
            flags |= bit;
        }
    }
    if alpha {
        flags |= 0x10;
    }
    let mut out = Vec::with_capacity(coded.len() + 64);
    out.extend(b"RIFF\0\0\0\0WEBPVP8X");
    out.extend(10u32.to_le_bytes());
    out.extend([flags, 0, 0, 0]);
    out.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    out.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    let chunk = |out: &mut Vec<u8>, id: &[u8; 4], data: &[u8]| -> Option<()> {
        out.extend(id);
        out.extend(u32::try_from(data.len()).ok()?.to_le_bytes());
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
        Some(())
    };
    if let Some(icc) = icc {
        chunk(&mut out, b"ICCP", icc)?;
    }
    for part in picture {
        out.extend_from_slice(part);
        if part.len() % 2 == 1 {
            out.push(0);
        }
    }
    if let Some(exif) = exif {
        chunk(&mut out, b"EXIF", exif)?;
    }
    if let Some(xmp) = xmp {
        chunk(&mut out, b"XMP ", xmp)?;
    }
    let riff = u32::try_from(out.len() - 8).ok()?;
    out[4..8].copy_from_slice(&riff.to_le_bytes());
    Some(out)
}

/// `bytes` (a JPEG, PNG or WebP) with `packet` as its XMP packet, put in
/// or replacing the one it has, every other byte as it was: how a copy of
/// unchanged pixels gets the album's info (issue 312). None when the file
/// cannot take it: another format, a packet too large for a JPEG segment,
/// or a WebP without the extended header.
pub fn replace_xmp(bytes: &[u8], packet: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len() + packet.len() + 64);
    if bytes.starts_with(&[0xff, 0xd8]) {
        let seg_len = u16::try_from(packet.len() + XMP_JPEG_PREFIX.len() + 2).ok()?;
        // Replace the packet's segment, or go after the EXIF segment, or
        // after the JFIF header, or first.
        let (at, old) = match jpeg_app_segment(bytes, 0xe1, XMP_JPEG_PREFIX) {
            Some((at, len)) => (at, 2 + len),
            None => {
                let after = |found: Option<(usize, usize)>| found.map(|(at, len)| at + 2 + len);
                let at = after(jpeg_app_segment(bytes, 0xe1, b"Exif\0\0"))
                    .or_else(|| after(jpeg_app_segment(bytes, 0xe0, b"JFIF\0")))
                    .unwrap_or(2);
                (at, 0)
            }
        };
        out.extend_from_slice(bytes.get(..at)?);
        out.extend([0xff, 0xe1]);
        out.extend(seg_len.to_be_bytes());
        out.extend_from_slice(XMP_JPEG_PREFIX);
        out.extend_from_slice(packet);
        out.extend_from_slice(bytes.get(at + old..)?);
    } else if bytes.starts_with(b"\x89PNG") {
        // Signature (8) and IHDR (4 length, 4 type, 13 data, 4 CRC).
        const AFTER_IHDR: usize = 33;
        if bytes.len() < AFTER_IHDR || &bytes[12..16] != b"IHDR" {
            return None;
        }
        let mut data = Vec::with_capacity(packet.len() + 24);
        data.extend_from_slice(XMP_PNG_KEYWORD);
        data.extend_from_slice(&[0, 0, 0, 0, 0]);
        data.extend_from_slice(packet);
        let n = u32::try_from(data.len()).ok()?;
        let (at, old) = match png_xmp_chunk(bytes) {
            Some((at, len)) => (at, 12 + len),
            None => (AFTER_IHDR, 0),
        };
        out.extend_from_slice(&bytes[..at]);
        out.extend(n.to_be_bytes());
        out.extend(b"iTXt");
        out.extend_from_slice(&data);
        out.extend(crc32(&[b"iTXt", &data]).to_be_bytes());
        out.extend_from_slice(bytes.get(at + old..)?);
    } else if bytes.len() >= 30 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        // Only a file with the extended header (VP8X) says it has XMP.
        if &bytes[12..16] != b"VP8X" {
            return None;
        }
        let n = u32::try_from(packet.len()).ok()?;
        let (at, old) = match chunk_at(bytes, 12, b"XMP ", true) {
            Some((at, len)) => (at, 8 + len + (len & 1)),
            None => (bytes.len(), 0),
        };
        out.extend_from_slice(&bytes[..at]);
        out.extend(b"XMP ");
        out.extend(n.to_le_bytes());
        out.extend_from_slice(packet);
        if packet.len() % 2 == 1 {
            out.push(0);
        }
        out.extend_from_slice(bytes.get(at + old..)?);
        out[20] |= 0x04; // the XMP flag of VP8X
        let riff = u32::try_from(out.len() - 8).ok()?;
        out[4..8].copy_from_slice(&riff.to_le_bytes());
    } else {
        return None;
    }
    Some(out)
}

/// Where a PNG's XMP `iTXt` chunk starts, and its data length.
fn png_xmp_chunk(b: &[u8]) -> Option<(usize, usize)> {
    let mut at = 8;
    while at + 12 <= b.len() {
        let len = u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize;
        let data = b.get(at + 8..at + 8 + len)?;
        b.get(at + 8 + len..at + 12 + len)?;
        match &b[at + 4..at + 8] {
            b"iTXt" if data.starts_with(XMP_PNG_KEYWORD) => return Some((at, len)),
            b"IEND" => return None,
            _ => {}
        }
        at += 12 + len;
    }
    None
}

/// Where a JPEG's first EXIF APP1 segment starts, and its length field.
fn jpeg_exif_segment(b: &[u8]) -> Option<(usize, usize)> {
    jpeg_app_segment(b, 0xe1, b"Exif\0\0")
}

/// Where a JPEG's first segment of `kind` whose data starts with `prefix`
/// starts, and its length field.
fn jpeg_app_segment(b: &[u8], kind: u8, prefix: &[u8]) -> Option<(usize, usize)> {
    let mut at = 2;
    while at + 4 <= b.len() {
        if b[at] != 0xff {
            return None;
        }
        let marker = b[at + 1];
        if marker == 0xff {
            at += 1;
            continue;
        }
        if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            at += 2;
            continue;
        }
        if marker == 0xda || marker == 0xd9 {
            return None;
        }
        let len = usize::from(u16::from_be_bytes([b[at + 2], b[at + 3]]));
        let data = b.get(at + 4..at + 2 + len)?;
        if marker == kind && data.starts_with(prefix) {
            return Some((at, len));
        }
        at += 2 + len.max(2);
    }
    None
}

/// Where the first chunk of `kind` starts, and its data length, in a PNG
/// (big-endian length first, a CRC after) or a RIFF file (type first,
/// little-endian length, padded to even).
fn chunk_at(b: &[u8], mut at: usize, kind: &[u8; 4], riff: bool) -> Option<(usize, usize)> {
    while at + 8 <= b.len() {
        let (k, len) = if riff {
            let l = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]);
            (&b[at..at + 4], l as usize)
        } else {
            let l = u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
            (&b[at + 4..at + 8], l as usize)
        };
        let tail = if riff { len & 1 } else { 4 };
        b.get(at + 8..at + 8 + len + tail)?;
        if k == kind {
            return Some((at, len));
        }
        at += 8 + len + tail;
    }
    None
}

/// The XMP packet of a PNG, JPEG or WebP in memory, for tests and checks.
pub fn xmp_of(bytes: &[u8]) -> Option<Vec<u8>> {
    blocks_of(bytes).1
}

/// The EXIF block of a PNG, JPEG or WebP in memory, for tests and checks.
pub fn exif_of(bytes: &[u8]) -> Option<Vec<u8>> {
    blocks_of(bytes).0
}

fn blocks_of(bytes: &[u8]) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    if bytes.starts_with(&[0xff, 0xd8]) {
        jpeg_blocks(bytes)
    } else if bytes.starts_with(b"\x89PNG") {
        png_blocks(bytes)
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        webp_blocks(bytes)
    } else {
        (None, None)
    }
}

/// The JPEG thumbnail IFD 1 points to, if any; for tests.
pub fn has_thumbnail(block: &[u8]) -> bool {
    let mut r = Cursor::new(block);
    let Some((o, at)) = order_of(&mut r) else {
        return false;
    };
    let Some((_, ifd1)) = read_ifd(&mut r, o, at) else {
        return false;
    };
    ifd1 != 0
        && read_ifd(&mut r, o, ifd1)
            .is_some_and(|(e, _)| e.iter().any(|e| e.tag == TAG_THUMB_OFFSET))
}

#[cfg(test)]
mod tests;
