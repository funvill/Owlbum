//! Export presets (issue 313): a named set of the Save as… dialog's
//! choices, without the folder. Owlbum ships [`built_in`]; the owner's own
//! are the `save_copies.presets` setting, and one can be written to a file
//! and read from one to share it (docs/06-editing-and-file-actions.md,
//! "Presets").

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use super::copies::{CopyFormat, CopyMetadata, CopyMode, CopyNames, CopyOptions};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::info::travel::AlbumInfo;
use crate::text;

/// The longest preset name, in characters.
pub const NAME_MAX: usize = 60;
/// The most presets of the owner's own.
pub const OWN_MAX: usize = 100;
/// The version a preset file says it is.
pub const FILE_VERSION: u64 = 1;
/// What a preset file's name ends in.
pub const FILE_SUFFIX: &str = ".owlbum-preset.json";

/// A named set of Save as… choices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CopyPreset {
    pub name: String,
    /// The choices; `folder` and `preset` are always null here.
    pub options: CopyOptions,
}

/// The built-in preset for a website gallery: a lossy WebP of 2,560
/// pixels under 3 MB in sRGB, named from the title, with the camera's
/// facts and the place but no private details, people or star.
pub const WEBSITE_GALLERY: &str = "Website gallery";

/// The presets Owlbum ships, in the order the dialog lists them.
pub fn built_in() -> Vec<CopyPreset> {
    vec![CopyPreset {
        name: WEBSITE_GALLERY.to_owned(),
        options: CopyOptions {
            folder: None,
            preset: None,
            mode: CopyMode::Changed,
            edits: true,
            resize: true,
            long_edge: 2560,
            limit: true,
            max_mb: 3,
            format: CopyFormat::Webp,
            quality: 85,
            lossless: false,
            srgb: true,
            names: CopyNames::Title,
            metadata: CopyMetadata::Keep,
            private: true,
            album: AlbumInfo {
                keywords: false,
                people: false,
                star: false,
                ..AlbumInfo::ALL
            },
            sidecar: false,
            manifest: true,
            // The keywords a site sorts by are its own: the owner types
            // theirs and saves a preset (issue 315).
            need_keywords: Vec::new(),
            check: true,
        },
    }]
}

/// `name` as a preset keeps it: trimmed, inner space runs made one, and
/// None when empty or over [`NAME_MAX`].
pub fn clean_name(name: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty() && name.chars().count() <= NAME_MAX).then_some(name)
}

fn parse(v: &Value) -> Option<CopyPreset> {
    let name = clean_name(v.get("name")?.as_str()?)?;
    let options: CopyOptions = serde_json::from_value(v.get("options")?.clone()).ok()?;
    options.in_range().then_some(CopyPreset {
        name,
        options: CopyOptions {
            folder: None,
            preset: None,
            ..options
        },
    })
}

fn is_built_in(name: &str) -> bool {
    built_in().iter().any(|p| p.name.eq_ignore_ascii_case(name))
}

/// The `save_copies.presets` setting's check when it is written: at most
/// [`OWN_MAX`] presets that each parse, no name twice (ignoring case) and
/// none a built-in preset's.
pub fn valid_list(v: &Value) -> bool {
    let Some(items) = v.as_array() else {
        return false;
    };
    let mut names = HashSet::new();
    items.len() <= OWN_MAX
        && items.iter().all(|item| {
            parse(item)
                .is_some_and(|p| !is_built_in(&p.name) && names.insert(p.name.to_lowercase()))
        })
}

/// The stored list as this version reads it: a preset that cannot be used
/// is dropped, as is one whose name was already seen.
pub fn clean_list(v: &Value) -> Value {
    let mut names = HashSet::new();
    let kept: Vec<Value> = v
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(parse)
        .filter(|p| !is_built_in(&p.name) && names.insert(p.name.to_lowercase()))
        .take(OWN_MAX)
        .filter_map(|p| serde_json::to_value(p).ok())
        .collect();
    Value::Array(kept)
}

/// The `save_copies.folders` setting's check: the folder last used with
/// each preset, by the preset's name.
pub fn valid_folders(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|m| m.len() <= 10 * OWN_MAX && m.values().all(Value::is_string))
}

/// The text of a preset file.
pub fn to_file(preset: &CopyPreset) -> String {
    let body = serde_json::json!({
        "owlbum_export_preset": FILE_VERSION,
        "name": preset.name,
        "options": CopyOptions { folder: None, preset: None, ..preset.options.clone() },
    });
    let mut text = serde_json::to_string_pretty(&body).unwrap_or_default();
    text.push('\n');
    text
}

/// The file name a preset is written to at first.
pub fn file_name(preset: &CopyPreset) -> String {
    format!("{}{FILE_SUFFIX}", super::copies::slug(&preset.name))
}

/// The preset a file holds. What this version does not know in it is
/// ignored.
///
/// # Errors
///
/// `setting_out_of_range` with a sentence for the owner when the text is
/// not a preset file, is from a newer Owlbum, or holds a choice this
/// version cannot use.
pub fn from_file(text: &str) -> AppResult<CopyPreset> {
    let bad = |m: &str| AppError::new(ErrorCode::SettingOutOfRange, m);
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| bad(text::files::PRESET_NOT_ONE))?;
    let version = v
        .get("owlbum_export_preset")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad(text::files::PRESET_NOT_ONE))?;
    if version == 0 {
        return Err(bad(text::files::PRESET_NOT_ONE));
    }
    if version > FILE_VERSION {
        return Err(bad(text::files::PRESET_NEWER));
    }
    parse(&v).ok_or_else(|| bad(text::files::PRESET_UNUSABLE))
}

/// `name`, or `name (2)` and so on, so that it is none of `taken`
/// (ignoring case) and no built-in preset's.
pub fn free_name(name: &str, taken: &[String]) -> String {
    let used = |n: &str| is_built_in(n) || taken.iter().any(|t| t.eq_ignore_ascii_case(n));
    if !used(name) {
        return name.to_owned();
    }
    (2..)
        .map(|n| {
            let tail = format!(" ({n})");
            let head: String = name.chars().take(NAME_MAX - tail.chars().count()).collect();
            format!("{}{tail}", head.trim_end())
        })
        .find(|n| !used(n))
        .unwrap_or_else(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_website_gallery_preset_is_what_the_readme_asks() {
        let p = &built_in()[0];
        let o = &p.options;
        assert_eq!(p.name, "Website gallery");
        assert!(o.in_range());
        assert_eq!(
            (o.format, o.lossless, o.quality),
            (CopyFormat::Webp, false, 85)
        );
        assert_eq!(
            (o.resize, o.long_edge, o.limit, o.max_mb),
            (true, 2560, true, 3)
        );
        assert!(o.srgb && o.private && o.edits);
        assert_eq!(o.names, CopyNames::Title);
        assert_eq!(o.metadata, CopyMetadata::Keep);
        assert!(o.album.typed && o.album.place && o.album.description);
        assert!(!o.album.people && !o.album.star && !o.album.keywords && !o.sidecar);
        assert!(o.manifest && o.check && o.need_keywords.is_empty());
    }

    #[test]
    fn a_preset_written_to_a_file_reads_back_the_same() {
        let mut p = built_in().remove(0);
        p.name = "My site".into();
        p.options.folder = Some("D:/private".into());
        let text = to_file(&p);
        assert!(
            !text.contains("D:/private"),
            "the folder is not in the file: {text}"
        );
        let back = from_file(&text).unwrap();
        p.options.folder = None;
        assert_eq!(back, p);
        assert_eq!(file_name(&p), "my-site.owlbum-preset.json");
    }

    #[test]
    fn a_file_that_is_not_a_preset_or_is_newer_is_refused_with_a_sentence() {
        for (text, says) in [
            ("not json", text::files::PRESET_NOT_ONE),
            (r#"{"name":"x","options":{}}"#, text::files::PRESET_NOT_ONE),
            (
                r#"{"owlbum_export_preset":2,"name":"x","options":{}}"#,
                text::files::PRESET_NEWER,
            ),
            (
                r#"{"owlbum_export_preset":1,"name":"x","options":{"quality":7}}"#,
                text::files::PRESET_UNUSABLE,
            ),
            (
                r#"{"owlbum_export_preset":1,"name":"x","options":{"format":"avif"}}"#,
                text::files::PRESET_UNUSABLE,
            ),
            (
                r#"{"owlbum_export_preset":1,"name":" ","options":{}}"#,
                text::files::PRESET_UNUSABLE,
            ),
        ] {
            let e = from_file(text).unwrap_err();
            assert_eq!(e.code, ErrorCode::SettingOutOfRange);
            assert_eq!(e.message, says, "{text}");
        }
        // What this version does not know is ignored.
        let p = from_file(
            r#"{"owlbum_export_preset":1,"name":" My  site ","later":1,"options":{"quality":80,"later":true}}"#,
        )
        .unwrap();
        assert_eq!(p.name, "My site");
        assert_eq!(p.options.quality, 80);
    }

    #[test]
    fn lists_refuse_repeats_and_built_in_names_and_reading_drops_them() {
        let one = json!({ "name": "Mine", "options": { "quality": 80 } });
        assert!(valid_list(&json!([one])));
        assert!(!valid_list(
            &json!([one, { "name": "MINE", "options": {} }])
        ));
        assert!(!valid_list(
            &json!([{ "name": "website gallery", "options": {} }])
        ));
        assert!(!valid_list(
            &json!([{ "name": "x", "options": { "max_mb": 0 } }])
        ));
        let cleaned = clean_list(&json!([
            one,
            { "name": "mine", "options": {} },
            { "name": "Website Gallery", "options": {} },
            { "name": "bad", "options": { "format": "avif" } },
            7
        ]));
        assert_eq!(cleaned.as_array().unwrap().len(), 1);
        assert!(valid_folders(&json!({ "Mine": "D:/Out" })));
        assert!(!valid_folders(&json!({ "Mine": 3 })));
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let taken = vec!["Mine".to_owned(), "mine (2)".to_owned()];
        assert_eq!(free_name("Other", &taken), "Other");
        assert_eq!(free_name("MINE", &taken), "MINE (3)");
        assert_eq!(free_name("Website gallery", &[]), "Website gallery (2)");
        let long = "x".repeat(NAME_MAX);
        assert_eq!(
            free_name(&long, std::slice::from_ref(&long))
                .chars()
                .count(),
            NAME_MAX
        );
    }
}
