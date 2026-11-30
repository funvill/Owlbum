//! The edit model: `PhotoEdit`, its stored form, parsing, identity, keys
//! and the quarter-turn operations (docs/06-editing-and-file-actions.md,
//! "The edit model").
//!
//! `parse_edit` is the only way an edit enters the program, from the
//! database or from the page. Light and colour are two parts: `tone`
//! (exposure, levels, whites, blacks, shadows, highlights and the curve,
//! one lookup table) and `colour` (one matrix), as issue 252 set out.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

/// Two numbers closer than this count as the same.
pub const TOLERANCE: f64 = 1e-4;

/// The largest straighten angle either way, in degrees.
pub const STRAIGHTEN_MAX: f64 = 45.0;

/// The smallest crop `parse_edit` accepts, as a fraction of the frame.
pub const CROP_MIN: f64 = 0.01;

/// The largest colour value either way.
pub const COLOUR_MAX: f64 = 100.0;

/// A crop, in fractions of the frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct CropRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl CropRect {
    /// The whole frame.
    pub const FULL: CropRect = CropRect {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
    };
}

/// The largest number of points a tone curve keeps.
pub const CURVE_MAX_POINTS: usize = 16;

/// The smallest gap between the levels' input black and white.
pub const LEVELS_MIN_GAP: f64 = 0.02;

/// The smallest levels gamma.
pub const GAMMA_MIN: f64 = 0.1;

/// The largest levels gamma.
pub const GAMMA_MAX: f64 = 10.0;

/// A black-and-white look, last in the colour step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Mono {
    /// Colour, unchanged.
    #[default]
    Off,
    /// Grey: Rec. 709 luma.
    Bw,
    /// The same grey, tinted warm.
    Sepia,
}

impl Mono {
    /// The stored word.
    pub fn word(self) -> &'static str {
        match self {
            Mono::Off => "off",
            Mono::Bw => "bw",
            Mono::Sepia => "sepia",
        }
    }

    fn index(self) -> u8 {
        match self {
            Mono::Off => 0,
            Mono::Bw => 1,
            Mono::Sepia => 2,
        }
    }
}

/// The colour step: each number from -100 to 100, 0 changes nothing, and
/// a mono look.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
pub struct Colour {
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub warmth: f64,
    /// + magenta, - green.
    #[serde(default)]
    pub tint: f64,
    #[serde(default)]
    pub mono: Mono,
}

impl Colour {
    /// No change.
    pub const NONE: Colour = Colour {
        brightness: 0.0,
        contrast: 0.0,
        saturation: 0.0,
        warmth: 0.0,
        tint: 0.0,
        mono: Mono::Off,
    };

    /// The five numbers, in the model's order.
    pub fn values(&self) -> [f64; 5] {
        [
            self.brightness,
            self.contrast,
            self.saturation,
            self.warmth,
            self.tint,
        ]
    }

    /// True when every number is 0 and mono is off.
    pub fn is_none(&self) -> bool {
        self.values().iter().all(|v| *v == 0.0) && self.mono == Mono::Off
    }
}

/// The levels: input black and white, and gamma.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct Levels {
    /// 0 to 1.
    pub black: f64,
    /// 0 to 1, at least [`LEVELS_MIN_GAP`] above `black`.
    pub white: f64,
    /// 0.1 to 10; 1 changes nothing.
    pub gamma: f64,
}

impl Levels {
    /// No change.
    pub const NONE: Levels = Levels {
        black: 0.0,
        white: 1.0,
        gamma: 1.0,
    };
}

impl Default for Levels {
    fn default() -> Self {
        Levels::NONE
    }
}

/// The tone step: one curve for R, G and B, built from these in order:
/// exposure, levels, whites and blacks, shadows and highlights, the curve.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct Tone {
    /// -100 to 100: two stops either way.
    pub exposure: f64,
    /// -100 to 100.
    pub highlights: f64,
    /// -100 to 100.
    pub shadows: f64,
    /// -100 to 100.
    pub whites: f64,
    /// -100 to 100.
    pub blacks: f64,
    pub levels: Levels,
    /// Points from 0 to 1, x strictly increasing; empty changes nothing.
    pub curve: Vec<[f64; 2]>,
}

impl Tone {
    /// No change.
    pub const NONE: Tone = Tone {
        exposure: 0.0,
        highlights: 0.0,
        shadows: 0.0,
        whites: 0.0,
        blacks: 0.0,
        levels: Levels::NONE,
        curve: Vec::new(),
    };

    /// The eight numbers, in key order.
    fn numbers(&self) -> [f64; 8] {
        [
            self.exposure,
            self.highlights,
            self.shadows,
            self.whites,
            self.blacks,
            self.levels.black,
            self.levels.white,
            self.levels.gamma,
        ]
    }

    /// True when the tone changes nothing.
    pub fn is_none(&self) -> bool {
        self.exposure == 0.0
            && self.highlights == 0.0
            && self.shadows == 0.0
            && self.whites == 0.0
            && self.blacks == 0.0
            && self.levels == Levels::NONE
            && self.curve.is_empty()
    }
}

/// One photo's edit, applied in a fixed order to the upright photo: flip,
/// quarter turn, straighten, crop, tone, colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct PhotoEdit {
    /// 0, 90, 180 or 270, clockwise.
    pub rotate: u16,
    /// Mirror left to right, before the turn.
    pub flip: bool,
    /// Degrees clockwise, -45 to 45.
    pub straighten: f64,
    /// Fractions of the frame.
    pub crop: CropRect,
    pub colour: Colour,
    #[serde(default)]
    pub tone: Tone,
}

/// The edit that changes nothing.
pub const IDENTITY: PhotoEdit = PhotoEdit {
    rotate: 0,
    flip: false,
    straighten: 0.0,
    crop: CropRect::FULL,
    colour: Colour::NONE,
    tone: Tone::NONE,
};

impl Default for PhotoEdit {
    fn default() -> Self {
        IDENTITY
    }
}

/// A quarter turn or a flip, as `edit_turn` and `edit_transform` take it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TurnOp {
    RotateLeft,
    RotateRight,
    Flip,
}

impl TurnOp {
    /// The undo step's label.
    pub fn label(self) -> &'static str {
        match self {
            TurnOp::RotateLeft => "rotate left",
            TurnOp::RotateRight => "rotate right",
            TurnOp::Flip => "flip",
        }
    }

    /// Applies the operation to `e`.
    pub fn apply(self, e: &PhotoEdit) -> PhotoEdit {
        match self {
            TurnOp::RotateLeft => rotate_left(e),
            TurnOp::RotateRight => rotate_right(e),
            TurnOp::Flip => flip(e),
        }
    }
}

fn finite(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite())
}

/// Parses, validates and clamps an edit (docs/06, "Parsing, validation and
/// clamping"). None when it is invalid.
pub fn parse_edit(json: &Value) -> Option<PhotoEdit> {
    let obj = json.as_object()?;
    let rotate = match obj.get("rotate").and_then(Value::as_u64) {
        Some(r @ (0 | 90 | 180 | 270)) => u16::try_from(r).ok()?,
        _ => return None,
    };
    // A float such as 90.0 is not one of the four values either.
    if obj.get("rotate").is_some_and(|v| !v.is_u64()) {
        return None;
    }
    let flip = match obj.get("flip") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return None,
    };
    let straighten = match obj.get("straighten") {
        None => 0.0,
        Some(v) => finite(Some(v))?.clamp(-STRAIGHTEN_MAX, STRAIGHTEN_MAX),
    };
    let crop = match obj.get("crop") {
        None => CropRect::FULL,
        Some(Value::Object(c)) => {
            let (x, y, w, h) = (
                finite(c.get("x"))?,
                finite(c.get("y"))?,
                finite(c.get("w"))?,
                finite(c.get("h"))?,
            );
            let w = w.clamp(CROP_MIN, 1.0);
            let h = h.clamp(CROP_MIN, 1.0);
            CropRect {
                x: x.clamp(0.0, 1.0 - w),
                y: y.clamp(0.0, 1.0 - h),
                w,
                h,
            }
        }
        Some(_) => return None,
    };
    let colour = match obj.get("colour") {
        Some(Value::Object(c)) => {
            let get = |k: &str| finite(c.get(k)).map_or(0.0, |v| v.clamp(-COLOUR_MAX, COLOUR_MAX));
            let mono = match c.get("mono").and_then(Value::as_str) {
                Some("bw") => Mono::Bw,
                Some("sepia") => Mono::Sepia,
                _ => Mono::Off,
            };
            Colour {
                brightness: get("brightness"),
                contrast: get("contrast"),
                saturation: get("saturation"),
                warmth: get("warmth"),
                tint: get("tint"),
                mono,
            }
        }
        _ => Colour::NONE,
    };
    let tone = match obj.get("tone") {
        Some(Value::Object(t)) => parse_tone(t),
        _ => Tone::NONE,
    };
    Some(PhotoEdit {
        rotate,
        flip,
        straighten,
        crop,
        colour,
        tone,
    })
}

/// The tone part of [`parse_edit`]: every field optional, numbers clamped,
/// a curve that is not valid dropped. Never invalid.
fn parse_tone(t: &Map<String, Value>) -> Tone {
    let get = |k: &str| finite(t.get(k)).map_or(0.0, |v| v.clamp(-COLOUR_MAX, COLOUR_MAX));
    let levels = match t.get("levels") {
        Some(Value::Object(l)) => {
            let black = finite(l.get("black")).map_or(0.0, |v| v.clamp(0.0, 1.0 - LEVELS_MIN_GAP));
            // Not clamp: black + gap can round to just above 1.
            let white =
                finite(l.get("white")).map_or(1.0, |v| v.min(1.0).max(black + LEVELS_MIN_GAP));
            let gamma = finite(l.get("gamma")).map_or(1.0, |v| v.clamp(GAMMA_MIN, GAMMA_MAX));
            Levels {
                black,
                white,
                gamma,
            }
        }
        _ => Levels::NONE,
    };
    Tone {
        exposure: get("exposure"),
        highlights: get("highlights"),
        shadows: get("shadows"),
        whites: get("whites"),
        blacks: get("blacks"),
        levels,
        curve: parse_curve(t.get("curve")),
    }
}

/// A curve's points: the first [`CURVE_MAX_POINTS`], each in 0..1 with x
/// strictly increasing, or empty (identity) when any of that fails. The
/// two corners alone are identity too, so identity has one form.
fn parse_curve(v: Option<&Value>) -> Vec<[f64; 2]> {
    let Some(Value::Array(items)) = v else {
        return Vec::new();
    };
    let mut points: Vec<[f64; 2]> = Vec::new();
    for item in items.iter().take(CURVE_MAX_POINTS) {
        let Some([x, y]) = item.as_array().map(Vec::as_slice) else {
            return Vec::new();
        };
        let (Some(x), Some(y)) = (finite(Some(x)), finite(Some(y))) else {
            return Vec::new();
        };
        let inside = (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y);
        let rising = points.last().is_none_or(|p| x > p[0]);
        if !inside || !rising {
            return Vec::new();
        }
        points.push([x, y]);
    }
    if points == [[0.0, 0.0], [1.0, 1.0]] {
        return Vec::new();
    }
    points
}

/// [`parse_edit`] of a stored text; None when it is not JSON or is invalid.
pub fn parse_stored(text: &str) -> Option<PhotoEdit> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| parse_edit(&v))
}

/// Rounds to four decimal places, with no `-0`.
pub fn round4(v: f64) -> f64 {
    let r = (v * 10_000.0).round() / 10_000.0;
    if r == 0.0 { 0.0 } else { r }
}

fn number(v: f64) -> Value {
    let r = round4(v);
    // Whole numbers are written without a fraction, as the spec's example.
    if r.fract() == 0.0 && r.abs() < 1e15 {
        #[allow(clippy::cast_possible_truncation)]
        Value::from(r as i64)
    } else {
        Value::from(r)
    }
}

/// The stored form: every field, numbers rounded to four decimal places.
pub fn to_stored(e: &PhotoEdit) -> String {
    let mut crop = Map::new();
    crop.insert("x".into(), number(e.crop.x));
    crop.insert("y".into(), number(e.crop.y));
    crop.insert("w".into(), number(e.crop.w));
    crop.insert("h".into(), number(e.crop.h));
    let mut colour = Map::new();
    colour.insert("brightness".into(), number(e.colour.brightness));
    colour.insert("contrast".into(), number(e.colour.contrast));
    colour.insert("saturation".into(), number(e.colour.saturation));
    colour.insert("warmth".into(), number(e.colour.warmth));
    colour.insert("tint".into(), number(e.colour.tint));
    colour.insert("mono".into(), Value::from(e.colour.mono.word()));
    let t = &e.tone;
    let mut levels = Map::new();
    levels.insert("black".into(), number(t.levels.black));
    levels.insert("white".into(), number(t.levels.white));
    levels.insert("gamma".into(), number(t.levels.gamma));
    let mut tone = Map::new();
    tone.insert("exposure".into(), number(t.exposure));
    tone.insert("highlights".into(), number(t.highlights));
    tone.insert("shadows".into(), number(t.shadows));
    tone.insert("whites".into(), number(t.whites));
    tone.insert("blacks".into(), number(t.blacks));
    tone.insert("levels".into(), Value::Object(levels));
    let curve = t
        .curve
        .iter()
        .map(|p| Value::Array(vec![number(p[0]), number(p[1])]))
        .collect();
    tone.insert("curve".into(), Value::Array(curve));
    let mut out = Map::new();
    out.insert("rotate".into(), Value::from(e.rotate));
    out.insert("flip".into(), Value::from(e.flip));
    out.insert("straighten".into(), number(e.straighten));
    out.insert("crop".into(), Value::Object(crop));
    out.insert("colour".into(), Value::Object(colour));
    out.insert("tone".into(), Value::Object(tone));
    Value::Object(out).to_string()
}

/// The stored value for `e`: None (NULL) for an identity edit.
pub fn stored_value(e: &PhotoEdit) -> Option<String> {
    (!is_identity(e)).then(|| to_stored(e))
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE
}

/// True when the edit changes nothing.
pub fn is_identity(e: &PhotoEdit) -> bool {
    e.rotate == 0
        && !e.flip
        && e.straighten == 0.0
        && e.colour.is_none()
        && e.tone.is_none()
        && near(e.crop.x, 0.0)
        && near(e.crop.y, 0.0)
        && near(e.crop.w, 1.0)
        && near(e.crop.h, 1.0)
}

/// True when `a` and `b` are the same edit: equal turn, flip, mono and
/// number of curve points, every number within [`TOLERANCE`].
pub fn same_edit(a: &PhotoEdit, b: &PhotoEdit) -> bool {
    let all = |e: &PhotoEdit| {
        let mut v = numbers(e).to_vec();
        v.push(e.colour.tint);
        v.extend(e.tone.numbers());
        v.extend(e.tone.curve.iter().flatten());
        v
    };
    a.rotate == b.rotate
        && a.flip == b.flip
        && a.colour.mono == b.colour.mono
        && a.tone.curve.len() == b.tone.curve.len()
        && all(a).iter().zip(all(b).iter()).all(|(x, y)| near(*x, *y))
}

/// True when the parts issue 252 added (tint, mono, tone) change nothing.
fn only_old_fields(e: &PhotoEdit) -> bool {
    e.colour.tint == 0.0 && e.colour.mono == Mono::Off && e.tone.is_none()
}

/// The nine numbers of an edit in key order.
fn numbers(e: &PhotoEdit) -> [f64; 9] {
    [
        e.straighten,
        e.crop.x,
        e.crop.y,
        e.crop.w,
        e.crop.h,
        e.colour.brightness,
        e.colour.contrast,
        e.colour.saturation,
        e.colour.warmth,
    ]
}

/// The 32-bit FNV-1a hash of `rotate,flip,straighten,x,y,w,h,brightness,
/// contrast,saturation,warmth` in base 36, with `flip` as 0 or 1 and each
/// other number as `round(v × 10000)`. When tint, mono or tone change
/// anything, `;tint,mono,exposure,highlights,shadows,whites,blacks,black,
/// white,gamma,n` follows, then `,x,y` for each of the curve's `n` points,
/// with mono as 0, 1 or 2. Otherwise the key is the one the edit had
/// before those fields (issue 252).
pub fn edit_key(e: &PhotoEdit) -> String {
    #[allow(clippy::cast_possible_truncation)]
    let n = |v: f64| ((v * 10_000.0).round() as i64).to_string();
    let mut text = format!("{},{}", e.rotate, u8::from(e.flip));
    for v in numbers(e) {
        text.push(',');
        text.push_str(&n(v));
    }
    if !only_old_fields(e) {
        text.push(';');
        text.push_str(&n(e.colour.tint));
        text.push(',');
        text.push_str(&e.colour.mono.index().to_string());
        for v in e.tone.numbers() {
            text.push(',');
            text.push_str(&n(v));
        }
        text.push(',');
        text.push_str(&e.tone.curve.len().to_string());
        for v in e.tone.curve.iter().flatten() {
            text.push(',');
            text.push_str(&n(*v));
        }
    }
    let mut hash: u32 = 0x811c_9dc5;
    for b in text.bytes() {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    base36(hash)
}

fn base36(mut n: u32) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// Turns the edit a quarter turn anticlockwise, keeping the same part of
/// the picture cropped.
pub fn rotate_left(e: &PhotoEdit) -> PhotoEdit {
    let c = e.crop;
    PhotoEdit {
        rotate: (e.rotate + 270) % 360,
        crop: CropRect {
            x: c.y,
            y: 1.0 - c.x - c.w,
            w: c.h,
            h: c.w,
        },
        ..e.clone()
    }
}

/// Turns the edit a quarter turn clockwise, keeping the same part of the
/// picture cropped.
pub fn rotate_right(e: &PhotoEdit) -> PhotoEdit {
    let c = e.crop;
    PhotoEdit {
        rotate: (e.rotate + 90) % 360,
        crop: CropRect {
            x: 1.0 - c.y - c.h,
            y: c.x,
            w: c.h,
            h: c.w,
        },
        ..e.clone()
    }
}

/// Mirrors what is on screen left to right. The stored flip comes before
/// the turn, so the turn and the straighten angle reverse too.
pub fn flip(e: &PhotoEdit) -> PhotoEdit {
    let c = e.crop;
    PhotoEdit {
        flip: !e.flip,
        rotate: (360 - e.rotate) % 360,
        straighten: if e.straighten == 0.0 {
            0.0
        } else {
            -e.straighten
        },
        crop: CropRect {
            x: 1.0 - c.x - c.w,
            ..c
        },
        colour: e.colour,
        tone: e.tone.clone(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn edit(v: Value) -> PhotoEdit {
        parse_edit(&v).unwrap()
    }

    #[test]
    fn the_parsing_table() {
        assert_eq!(parse_edit(&json!([1])), None, "not an object");
        assert_eq!(parse_edit(&json!({})), None, "rotate is required");
        assert_eq!(parse_edit(&json!({ "rotate": 45 })), None);
        assert_eq!(parse_edit(&json!({ "rotate": 90.0 })), None);
        assert_eq!(parse_edit(&json!({ "rotate": "90" })), None);
        assert_eq!(edit(json!({ "rotate": 0 })), IDENTITY);
        assert_eq!(parse_edit(&json!({ "rotate": 0, "flip": "yes" })), None);
        assert_eq!(parse_edit(&json!({ "rotate": 0, "straighten": "1" })), None);
        assert_eq!(
            edit(json!({ "rotate": 0, "straighten": 80 })).straighten,
            45.0
        );
        assert_eq!(
            edit(json!({ "rotate": 0, "straighten": -80 })).straighten,
            -45.0
        );
        assert_eq!(parse_edit(&json!({ "rotate": 0, "crop": 1 })), None);
        assert_eq!(
            parse_edit(&json!({ "rotate": 0, "crop": { "x": 0, "y": 0, "w": 1 } })),
            None
        );
        let c = edit(json!({ "rotate": 0, "crop": { "x": 0.5, "y": 2, "w": 0, "h": 0.6 } })).crop;
        assert_eq!(
            c,
            CropRect {
                x: 0.5,
                y: 0.4,
                w: 0.01,
                h: 0.6
            },
            "w to 0.01, then y to 1 - h"
        );
        let c = edit(json!({ "rotate": 0, "crop": { "x": 0.9, "y": 0, "w": 0.5, "h": 1 } })).crop;
        assert_eq!(c.x, 0.5);
        assert_eq!(
            edit(json!({ "rotate": 0, "colour": 3 })).colour,
            Colour::NONE
        );
        let c = edit(json!({ "rotate": 0, "colour": { "brightness": 500, "contrast": "x", "saturation": -300, "warmth": 5 } })).colour;
        assert_eq!(
            c,
            Colour {
                brightness: 100.0,
                contrast: 0.0,
                saturation: -100.0,
                warmth: 5.0,
                ..Colour::NONE
            }
        );
        assert_eq!(
            edit(json!({ "rotate": 0, "other": 1 })),
            IDENTITY,
            "dropped"
        );
    }

    #[test]
    fn the_new_fields_parse_and_clamp() {
        let e = edit(
            json!({ "rotate": 0, "colour": { "tint": 300, "mono": "sepia" }, "tone": {
            "exposure": -500, "highlights": 20, "shadows": "x", "whites": 101, "blacks": -7,
            "levels": { "black": 0.995, "white": 0.2, "gamma": 50 },
            "curve": [[0, 0.1], [0.5, 0.6], [1, 0.9]]
        } }),
        );
        assert_eq!((e.colour.tint, e.colour.mono), (100.0, Mono::Sepia));
        let t = &e.tone;
        assert_eq!(
            (t.exposure, t.highlights, t.shadows, t.whites, t.blacks),
            (-100.0, 20.0, 0.0, 100.0, -7.0)
        );
        assert_eq!(t.levels.black, 1.0 - LEVELS_MIN_GAP);
        assert!((t.levels.white - 1.0).abs() < 1e-9 && t.levels.gamma == GAMMA_MAX);
        assert_eq!(t.curve, vec![[0.0, 0.1], [0.5, 0.6], [1.0, 0.9]]);
        let curve = |c: Value| {
            edit(json!({ "rotate": 0, "tone": { "curve": c } }))
                .tone
                .curve
        };
        assert!(
            curve(json!([[0.5, 0.5], [0.4, 0.6]])).is_empty(),
            "unsorted"
        );
        assert!(
            curve(json!([[0.5, 0.5], [0.5, 0.6]])).is_empty(),
            "x repeats"
        );
        assert!(curve(json!([[0.5, 1.5]])).is_empty(), "out of range");
        assert!(curve(json!([[0.5, "a"]])).is_empty(), "not a number");
        assert!(
            curve(json!([[0, 0], [1, 1]])).is_empty(),
            "the corners are identity"
        );
        assert!(curve(json!(3)).is_empty());
        let many: Vec<Value> = (0..20).map(|i| json!([f64::from(i) / 20.0, 0.5])).collect();
        assert_eq!(curve(Value::Array(many)).len(), CURVE_MAX_POINTS);
        let mono = |m: Value| {
            edit(json!({ "rotate": 0, "colour": { "mono": m } }))
                .colour
                .mono
        };
        assert_eq!(mono(json!("bw")), Mono::Bw);
        assert_eq!(mono(json!("grey")), Mono::Off);
        assert_eq!(mono(json!(1)), Mono::Off);
        assert_eq!(edit(json!({ "rotate": 0, "tone": 5 })), IDENTITY);
        let l = edit(json!({ "rotate": 0, "tone": { "levels": { "black": 0.5, "white": 0.4 } } }))
            .tone
            .levels;
        assert!(
            (l.white - 0.52).abs() < 1e-9,
            "white at least 0.02 above black"
        );
    }

    #[test]
    fn the_new_fields_round_trip_and_change_the_key() {
        let e = edit(
            json!({ "rotate": 0, "colour": { "tint": -12.5, "mono": "bw" }, "tone": {
            "exposure": 25, "levels": { "black": 0.1, "white": 0.9, "gamma": 1.2 },
            "curve": [[0.25, 0.2], [0.75, 0.8]]
        } }),
        );
        let text = to_stored(&e);
        assert_eq!(parse_stored(&text), Some(e.clone()));
        let v: Value = serde_json::from_str(&to_stored(&IDENTITY)).unwrap();
        assert_eq!(v["colour"]["mono"], json!("off"));
        assert_eq!(
            v["tone"],
            json!({ "exposure": 0, "highlights": 0, "shadows": 0, "whites": 0, "blacks": 0,
                "levels": { "black": 0, "white": 1, "gamma": 1 }, "curve": [] })
        );
        let colour = |c: Colour| PhotoEdit {
            colour: c,
            ..IDENTITY
        };
        let tone = |t: Tone| PhotoEdit {
            tone: t,
            ..IDENTITY
        };
        let changes = [
            colour(Colour {
                tint: 1.0,
                ..Colour::NONE
            }),
            colour(Colour {
                mono: Mono::Bw,
                ..Colour::NONE
            }),
            colour(Colour {
                mono: Mono::Sepia,
                ..Colour::NONE
            }),
            tone(Tone {
                exposure: 1.0,
                ..Tone::NONE
            }),
            tone(Tone {
                levels: Levels {
                    gamma: 2.0,
                    ..Levels::NONE
                },
                ..Tone::NONE
            }),
            tone(Tone {
                curve: vec![[0.5, 0.6]],
                ..Tone::NONE
            }),
            tone(Tone {
                curve: vec![[0.5, 0.6], [0.7, 0.8]],
                ..Tone::NONE
            }),
        ];
        let mut keys = std::collections::HashSet::new();
        keys.insert(edit_key(&IDENTITY));
        for c in &changes {
            assert!(!is_identity(c), "{c:?}");
            assert!(!same_edit(c, &IDENTITY), "{c:?}");
            assert!(keys.insert(edit_key(c)), "a distinct key for {c:?}");
        }
        let f = flip(&changes[5]);
        assert_eq!(f.tone, changes[5].tone, "a flip keeps the tone");
    }

    #[test]
    fn the_stored_form_round_trips() {
        let e = edit(
            json!({"rotate":90,"flip":false,"straighten":-2.5,"crop":{"x":0.1,"y":0.05,"w":0.8,"h":0.9},"colour":{"brightness":10,"contrast":0,"saturation":-20,"warmth":5}}),
        );
        let text = to_stored(&e);
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            json!({"rotate":90,"flip":false,"straighten":-2.5,"crop":{"x":0.1,"y":0.05,"w":0.8,"h":0.9},"colour":{"brightness":10,"contrast":0,"saturation":-20,"warmth":5,"tint":0,"mono":"off"},"tone":{"exposure":0,"highlights":0,"shadows":0,"whites":0,"blacks":0,"levels":{"black":0,"white":1,"gamma":1},"curve":[]}})
        );
        assert!(
            text.contains(r#""brightness":10,"#),
            "whole numbers as integers"
        );
        assert_eq!(parse_stored(&text), Some(e));
        let odd = PhotoEdit {
            straighten: 1.234_567,
            ..IDENTITY
        };
        assert_eq!(parse_stored(&to_stored(&odd)).unwrap().straighten, 1.2346);
        assert_eq!(stored_value(&IDENTITY), None, "identity is NULL");
        assert_eq!(parse_stored("not json"), None);
    }

    #[test]
    fn identity_and_keys() {
        let changes = [
            PhotoEdit {
                rotate: 90,
                ..IDENTITY
            },
            PhotoEdit {
                flip: true,
                ..IDENTITY
            },
            PhotoEdit {
                straighten: 0.5,
                ..IDENTITY
            },
            PhotoEdit {
                crop: CropRect {
                    x: 0.1,
                    y: 0.0,
                    w: 0.9,
                    h: 1.0,
                },
                ..IDENTITY
            },
            PhotoEdit {
                colour: Colour {
                    brightness: 1.0,
                    ..Colour::NONE
                },
                ..IDENTITY
            },
            PhotoEdit {
                colour: Colour {
                    contrast: 1.0,
                    ..Colour::NONE
                },
                ..IDENTITY
            },
            PhotoEdit {
                colour: Colour {
                    saturation: 1.0,
                    ..Colour::NONE
                },
                ..IDENTITY
            },
            PhotoEdit {
                colour: Colour {
                    warmth: 1.0,
                    ..Colour::NONE
                },
                ..IDENTITY
            },
        ];
        assert!(is_identity(&IDENTITY));
        let tiny = PhotoEdit {
            crop: CropRect {
                x: 0.000_05,
                y: 0.0,
                w: 0.999_95,
                h: 1.0,
            },
            ..IDENTITY
        };
        assert!(is_identity(&tiny), "within 1e-4");
        let mut keys = std::collections::HashSet::new();
        keys.insert(edit_key(&IDENTITY));
        for e in changes {
            assert!(!is_identity(&e), "{e:?}");
            assert!(!same_edit(&e, &IDENTITY));
            assert!(keys.insert(edit_key(&e)), "a distinct key for {e:?}");
            assert_eq!(edit_key(&e), edit_key(&e.clone()));
        }
        assert!(same_edit(&tiny, &IDENTITY));
        // FNV-1a of "0,0,0,0,0,10000,10000,0,0,0,0".
        assert_eq!(
            edit_key(&IDENTITY),
            base36(fnv("0,0,0,0,0,10000,10000,0,0,0,0"))
        );
    }

    fn fnv(s: &str) -> u32 {
        s.bytes().fold(0x811c_9dc5, |h: u32, b| {
            (h ^ u32::from(b)).wrapping_mul(16_777_619)
        })
    }

    fn sample() -> PhotoEdit {
        PhotoEdit {
            rotate: 90,
            flip: false,
            straighten: 3.5,
            crop: CropRect {
                x: 0.1,
                y: 0.2,
                w: 0.3,
                h: 0.4,
            },
            colour: Colour {
                brightness: 10.0,
                ..Colour::NONE
            },
            tone: Tone::NONE,
        }
    }

    #[test]
    fn turning_four_times_or_flipping_twice_gives_the_edit_back() {
        let e = sample();
        let four = |op: fn(&PhotoEdit) -> PhotoEdit| op(&op(&op(&op(&e))));
        assert!(same_edit(&four(rotate_left), &e));
        assert!(same_edit(&four(rotate_right), &e));
        assert!(same_edit(&flip(&flip(&e)), &e));
        assert!(same_edit(&rotate_right(&rotate_left(&e)), &e));
        assert_eq!(rotate_right(&IDENTITY).rotate, 90);
        assert_eq!(rotate_left(&IDENTITY).rotate, 270);
        let f = flip(&e);
        assert_eq!((f.rotate, f.flip, f.straighten), (270, true, -3.5));
        assert_eq!(f.colour, e.colour);
        assert!(is_identity(
            &TurnOp::Flip.apply(&TurnOp::Flip.apply(&IDENTITY))
        ));
    }
}
