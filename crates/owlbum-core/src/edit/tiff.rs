//! Writes a 16-bit TIFF (docs/06-editing-and-file-actions.md, "Output";
//! issue 309).
//!
//! An EXIF block is itself a small TIFF file, so it starts the file and
//! every offset in it (the maker note above all) still reads correctly.
//! The profile, the XMP packet and the pixels follow, then the picture's
//! directory: the block's IFD 0 entries with the picture's own tags. The
//! header is pointed at it, and any thumbnail directory is unlinked.

use std::io::Cursor;

use miniz_oxide::deflate::compress_to_vec_zlib;

use super::metadata::{Order, Raw, order_of, push_ifd, put, read_ifd};

const BYTE: u16 = 1;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;
const UNDEFINED: u16 = 7;

/// IFD 0 tags that say how a file stores its pixels: never taken from the
/// EXIF block, which describes another file.
const STRUCTURE: [u16; 33] = [
    0x00fe, 0x00ff, 0x0100, 0x0101, 0x0102, 0x0103, 0x0106, 0x0107, 0x0108, 0x0109, 0x010a, 0x0111,
    0x0115, 0x0116, 0x0117, 0x0118, 0x0119, 0x011c, 0x013d, 0x0140, 0x0142, 0x0143, 0x0144, 0x0145,
    0x014a, 0x0152, 0x0153, 0x015b, 0x0201, 0x0202, 0x0211, 0x0213, 0x02bc,
];
const TAG_ORIENTATION: u16 = 0x0112;
const TAG_ICC: u16 = 0x8773;
const TAG_XMP: u16 = 0x02bc;

const ROWS_PER_STRIP: usize = 64;
/// Deflate's level: 16-bit pixels gain very little from a slower one.
const LEVEL: u8 = 4;

/// A picture to write.
pub struct Picture<'a> {
    pub width: u32,
    pub height: u32,
    /// RGBA samples.
    pub rgba: &'a [u16],
    /// Whether the alpha samples are written.
    pub alpha: bool,
    pub exif: Option<Vec<u8>>,
    pub xmp: Option<&'a [u8]>,
    pub icc: &'a [u8],
}

/// One strip: each sample as its difference from the pixel at its left
/// (TIFF predictor 2), in byte order `o`, then Deflate.
fn strip(rgba: &[u16], width: usize, channels: usize, o: Order) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(rgba.len() / 4 * channels * 2);
    for row in rgba.chunks(width * 4) {
        let mut left = [0u16; 4];
        for p in row.as_chunks::<4>().0 {
            for c in 0..channels {
                bytes.extend(o.put16(p[c].wrapping_sub(left[c])));
            }
            left = *p;
        }
    }
    compress_to_vec_zlib(&bytes, LEVEL)
}

/// Every strip of the picture, compressed on all the processor's cores.
fn strips(p: &Picture<'_>, channels: usize, o: Order) -> Vec<Vec<u8>> {
    let width = p.width as usize;
    let parts: Vec<&[u16]> = p.rgba.chunks(width * 4 * ROWS_PER_STRIP).collect();
    let mut out = vec![Vec::new(); parts.len()];
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let share = parts.len().div_ceil(workers).max(1);
    std::thread::scope(|s| {
        for (from, to) in parts.chunks(share).zip(out.chunks_mut(share)) {
            s.spawn(move || {
                for (src, dst) in from.iter().zip(to) {
                    *dst = strip(src, width, channels, o);
                }
            });
        }
    });
    out
}

/// Appends a value too long for its entry, at an even offset, and answers
/// the entry.
fn far(
    out: &mut Vec<u8>,
    o: Order,
    tag: u16,
    kind: u16,
    count: usize,
    bytes: &[u8],
) -> Option<Raw> {
    if out.len() % 2 == 1 {
        out.push(0);
    }
    let at = u32::try_from(out.len()).ok()?;
    out.extend_from_slice(bytes);
    Some(Raw {
        tag,
        kind,
        count: u32::try_from(count).ok()?,
        field: o.put32(at),
    })
}

fn near(o: Order, tag: u16, kind: u16, v: u32) -> Raw {
    Raw {
        tag,
        kind,
        count: 1,
        field: o.field(kind, v),
    }
}

/// The LONGs of `values` under `tag`.
fn longs(out: &mut Vec<u8>, o: Order, tag: u16, values: &[u32]) -> Option<Raw> {
    if let [one] = values {
        return Some(near(o, tag, LONG, *one));
    }
    let bytes: Vec<u8> = values.iter().flat_map(|&v| o.put32(v)).collect();
    far(out, o, tag, LONG, values.len(), &bytes)
}

/// The file's bytes. None when it would pass TIFF's 4 GB.
pub fn write(p: Picture<'_>) -> Option<Vec<u8>> {
    let channels: usize = if p.alpha { 4 } else { 3 };
    let block = p.exif.as_ref().and_then(|b| {
        let mut r = Cursor::new(b);
        let (o, at) = order_of(&mut r)?;
        Some((o, read_ifd(&mut r, o, at)?.0))
    });
    let (o, mut entries, mut out) = match block {
        Some((o, e)) => (o, e, p.exif.clone().unwrap_or_default()),
        None => (Order { le: true }, Vec::new(), b"II*\0\0\0\0\0".to_vec()),
    };
    entries.retain(|e| !STRUCTURE.contains(&e.tag) && e.tag != TAG_ICC);
    entries.sort_by_key(|e| e.tag);
    entries.dedup_by_key(|e| e.tag);

    let icc = far(&mut out, o, TAG_ICC, UNDEFINED, p.icc.len(), p.icc)?;
    put(&mut entries, icc);
    if let Some(x) = p.xmp.filter(|x| x.len() > 4) {
        let e = far(&mut out, o, TAG_XMP, BYTE, x.len(), x)?;
        put(&mut entries, e);
    }
    let shorts = |v: u16| -> Vec<u8> { (0..channels).flat_map(|_| o.put16(v)).collect() };
    let bits = far(&mut out, o, 0x0102, SHORT, channels, &shorts(16))?;
    put(&mut entries, bits);
    let unsigned = far(&mut out, o, 0x0153, SHORT, channels, &shorts(1))?;
    put(&mut entries, unsigned);
    if !entries.iter().any(|e| e.tag == 0x011a || e.tag == 0x011b) {
        let dpi = [o.put32(72), o.put32(1)].concat();
        for tag in [0x011a, 0x011b] {
            let e = far(&mut out, o, tag, RATIONAL, 1, &dpi)?;
            put(&mut entries, e);
        }
        put(&mut entries, near(o, 0x0128, SHORT, 2));
    }

    let mut offsets = Vec::new();
    let mut counts = Vec::new();
    for s in strips(&p, channels, o) {
        if out.len() % 2 == 1 {
            out.push(0);
        }
        offsets.push(u32::try_from(out.len()).ok()?);
        counts.push(u32::try_from(s.len()).ok()?);
        out.extend(s);
    }
    let e = longs(&mut out, o, 0x0111, &offsets)?;
    put(&mut entries, e);
    let e = longs(&mut out, o, 0x0117, &counts)?;
    put(&mut entries, e);
    for (tag, kind, v) in [
        (0x0100, LONG, p.width),
        (0x0101, LONG, p.height),
        (0x0103, SHORT, 8), // Deflate
        (0x0106, SHORT, 2), // RGB
        (TAG_ORIENTATION, SHORT, 1),
        (0x0115, SHORT, if p.alpha { 4 } else { 3 }),
        (0x0116, LONG, u32::try_from(ROWS_PER_STRIP).ok()?),
        (0x011c, SHORT, 1), // RGB samples side by side
        (0x013d, SHORT, 2), // differences from the left
    ] {
        put(&mut entries, near(o, tag, kind, v));
    }
    if p.alpha {
        put(&mut entries, near(o, 0x0152, SHORT, 2));
    }
    let at = push_ifd(&mut out, o, &entries, 0)?;
    out.get_mut(4..8)?.copy_from_slice(&o.put32(at));
    Some(out)
}
