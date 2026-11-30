//! Edit presets (issue 255; docs/06-editing-and-file-actions.md,
//! "Presets"): a named light-and-colour setting, a [`Colour`] and a
//! [`Tone`], never geometry. The built-in list lives here, beside the
//! model, so its values are tested where the model is; the owner's own
//! presets live in the `edit.presets` setting.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;

use super::model::{Colour, Mono, PhotoEdit, Tone, parse_edit};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::text;

/// The longest preset name, in characters.
pub const NAME_MAX: usize = 60;

/// The most presets of the owner's the setting keeps.
pub const OWN_MAX: usize = 100;

/// A preset's light and colour, as `edit_apply_preset` takes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Look {
    pub colour: Colour,
    pub tone: Tone,
}

impl Look {
    /// `edit`'s turn, flip, straighten and crop with this look's colour and tone.
    pub fn applied_to(&self, edit: &PhotoEdit) -> PhotoEdit {
        PhotoEdit {
            colour: self.colour,
            tone: self.tone.clone(),
            ..edit.clone()
        }
    }
}

/// A preset of the owner's, as the `edit.presets` setting holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct EditPreset {
    /// Unique among the owner's presets, ignoring case.
    pub name: String,
    pub colour: Colour,
    pub tone: Tone,
}

/// A built-in preset. The page names it from `id` (its own strings).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct BuiltinPreset {
    /// `warm`, `cool`, `punchy`, `soft`, `vivid`, `matte`, `bw`,
    /// `bw_high`, `sepia`.
    pub id: String,
    pub colour: Colour,
    pub tone: Tone,
}

/// A look as the page sends it, kept as JSON until [`LookInput::parse`]
/// checks and clamps it; the page's type is `Look`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(transparent)]
#[ts(as = "Look")]
pub struct LookInput(pub Value);

impl LookInput {
    /// The look, clamped as an edit's colour and tone are; `edit_invalid`
    /// when it is not one.
    pub fn parse(&self) -> AppResult<Look> {
        parse_look(&self.0)
            .ok_or_else(|| AppError::new(ErrorCode::EditInvalid, text::edit::INVALID))
    }
}

/// A look from JSON `{ colour, tone }`: `colour` must be an object, `tone`
/// may be left out. Numbers are clamped as [`parse_edit`] clamps them.
pub fn parse_look(v: &Value) -> Option<Look> {
    let obj = v.as_object()?;
    let colour = obj.get("colour").filter(|c| c.is_object())?;
    let tone = match obj.get("tone") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(t @ Value::Object(_)) => t.clone(),
        Some(_) => return None,
    };
    let edit = parse_edit(&json!({ "rotate": 0, "colour": colour, "tone": tone }))?;
    Some(Look {
        colour: edit.colour,
        tone: edit.tone,
    })
}

/// A trimmed name of 1 to [`NAME_MAX`] characters.
fn name_of(v: Option<&Value>) -> Option<String> {
    let name = v?.as_str()?.trim();
    let n = name.chars().count();
    (1..=NAME_MAX).contains(&n).then(|| name.to_owned())
}

/// One stored preset of the owner's; None when it cannot be used.
pub fn parse_preset(v: &Value) -> Option<EditPreset> {
    let name = name_of(v.get("name"))?;
    let look = parse_look(v)?;
    Some(EditPreset {
        name,
        colour: look.colour,
        tone: look.tone,
    })
}

/// The `edit.presets` setting's check when it is written: a list of at
/// most [`OWN_MAX`] presets that each parse, with no name twice (ignoring
/// case).
pub fn valid_list(v: &Value) -> bool {
    let Some(items) = v.as_array() else {
        return false;
    };
    if items.len() > OWN_MAX {
        return false;
    }
    let mut names = std::collections::HashSet::new();
    items
        .iter()
        .all(|item| parse_preset(item).is_some_and(|p| names.insert(p.name.to_lowercase())))
}

/// The stored `edit.presets` value as this version reads it: each preset
/// that cannot be used is dropped, as is a later one with a name already
/// seen, and the rest are clamped. Not a list reads as none.
pub fn clean_list(v: &Value) -> Value {
    let mut names = std::collections::HashSet::new();
    let kept: Vec<Value> = v
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(parse_preset)
        .filter(|p| names.insert(p.name.to_lowercase()))
        .take(OWN_MAX)
        .filter_map(|p| serde_json::to_value(p).ok())
        .collect();
    Value::Array(kept)
}

fn colour(contrast: f64, saturation: f64, warmth: f64, mono: Mono) -> Colour {
    Colour {
        contrast,
        saturation,
        warmth,
        mono,
        ..Colour::NONE
    }
}

fn curve(points: &[[f64; 2]]) -> Tone {
    Tone {
        curve: points.to_vec(),
        ..Tone::NONE
    }
}

fn preset(id: &str, colour: Colour, tone: Tone) -> BuiltinPreset {
    BuiltinPreset {
        id: id.to_owned(),
        colour,
        tone,
    }
}

/// The built-in presets, in the order the page shows them.
pub fn builtin() -> Vec<BuiltinPreset> {
    let none = Tone::NONE;
    vec![
        preset("warm", colour(0.0, 10.0, 40.0, Mono::Off), none.clone()),
        preset("cool", colour(0.0, 5.0, -40.0, Mono::Off), none.clone()),
        preset(
            "punchy",
            colour(20.0, 30.0, 0.0, Mono::Off),
            curve(&[[0.25, 0.22], [0.75, 0.78]]),
        ),
        preset(
            "soft",
            colour(-20.0, 0.0, 0.0, Mono::Off),
            Tone {
                highlights: -30.0,
                shadows: 30.0,
                ..Tone::NONE
            },
        ),
        preset("vivid", colour(10.0, 50.0, 0.0, Mono::Off), none.clone()),
        preset(
            "matte",
            colour(-10.0, -10.0, 0.0, Mono::Off),
            curve(&[[0.0, 0.1], [0.5, 0.52], [1.0, 0.96]]),
        ),
        preset("bw", colour(15.0, 0.0, 0.0, Mono::Bw), none.clone()),
        preset(
            "bw_high",
            colour(10.0, 0.0, 0.0, Mono::Bw),
            curve(&[[0.25, 0.15], [0.75, 0.85]]),
        ),
        preset("sepia", colour(0.0, 0.0, 0.0, Mono::Sepia), none),
    ]
}

#[cfg(test)]
mod tests;
