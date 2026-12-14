//! Taggers (docs/07-tagging.md, "Taggers"): the list of jobs the user
//! builds, each a name, a method, a model and the method's options. The
//! list belongs to this computer and is kept in `app.sqlite` as the setting
//! `tagging.taggers`; the results belong to the album, keyed by tagger id
//! and model id.
//!
//! This module holds the record, the checks that need no catalogue, the
//! upgrade from the three fixed parts of earlier versions, and the ids.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

pub use super::catalogue::Method;
use super::catalogue::{Catalogue, Family, ModelChoice};
use super::classify;
use super::local::{self, Program};
use super::results::{MAX_KEYWORDS, Scoring};
use super::zeroshot;
use crate::error::{AppError, ErrorCode};
use crate::text::tagging as words;

/// The setting that holds the list.
pub const SETTING: &str = "tagging.taggers";
/// The setting that names the tagger search by meaning uses (null: the
/// first Match words tagger whose model makes vectors).
pub const MEANING_SETTING: &str = "tagging.meaning";
/// The three settings of earlier versions, read once by the upgrade.
pub const OLD_SETTINGS: [&str; 3] = ["tagging.describe", "tagging.keywords", "tagging.species"];

/// The ids of the taggers made from the three fixed parts. They are the
/// part names `tags.part` held before schema version 4, so the album
/// migration needs to know nothing about this computer.
pub const DESCRIBE_ID: &str = "describe";
pub const KEYWORDS_ID: &str = "keywords";
pub const SPECIES_ID: &str = "species";
/// The tagger that finds faces (issue 338).
pub const FACES_ID: &str = "faces";
/// The tagger id of the colour keyword in `photo_labels`: it comes from the
/// scan, not a tagger. No tagger can have it.
pub const COLOUR_ID: &str = "colour";

/// The longest name, in characters.
pub const MAX_NAME: usize = 60;
/// The most words in a tagger's own list.
pub const MAX_OWN_WORDS: usize = 1000;
/// The longest word of an own list, in characters.
pub const MAX_WORD: usize = 100;
/// The most labels a tagger may keep.
pub const MAX_LABELS: u32 = 100;

/// The word list a Match words tagger compares the picture with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum WordList {
    /// The built-in 564 keywords (the appendix of docs/07).
    Keywords,
    /// The built-in species list (31,344 birds and insects).
    Species,
    /// The tagger's own words (`own_words`).
    Own,
}

/// A method's options. Each is optional; a missing one takes the model's
/// or the method's default.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct TaggerOptions {
    /// Match words: the list. Null: the model's own kind of list (CLIP: the
    /// keywords; a CLIP species model: the species list).
    pub words: Option<WordList>,
    /// Match words with `words: own`: the words, lower case.
    pub own_words: Vec<String>,
    /// The smallest score a label needs, above 0 and at most 1.
    pub threshold: Option<f32>,
    /// The most labels kept for a photo, 1 to 100.
    pub max_labels: Option<u32>,
    /// Local program: the command or the address on this computer.
    pub program: Option<Program>,
    /// Local program: the most seconds a photo may take, 1 to 600; null:
    /// 60.
    pub time_limit: Option<u32>,
    /// Classify: Look closer (issue 310), the model also sees overlapping
    /// parts of the photo, so a small subject is seen larger. Slower.
    pub look_closer: bool,
}

/// One tagger of the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Tagger {
    /// Made when the tagger is created and never changed: `describe`,
    /// `keywords` or `species` for the taggers of earlier versions' parts,
    /// otherwise `t-` and 12 hex digits.
    pub id: String,
    /// Chosen by the user, unique ignoring case.
    pub name: String,
    pub method: Method,
    /// The catalogue model it runs (null for a Local program).
    pub model_id: Option<String>,
    #[serde(default)]
    pub options: TaggerOptions,
    /// A paused tagger is kept but does not run.
    #[serde(default)]
    pub paused: bool,
}

/// What `tagging_tagger_add` and `tagging_tagger_update` take: a tagger
/// without its id and pause.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct TaggerDraft {
    pub name: String,
    pub method: Method,
    pub model_id: Option<String>,
    #[serde(default)]
    pub options: TaggerOptions,
}

/// `tagging_taggers`'s reply and the reply of every change to the list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct TaggerList {
    /// In the order they run.
    pub taggers: Vec<Tagger>,
    /// The tagger search by meaning uses, or null when none can.
    pub meaning: Option<String>,
    /// The user's own pick for search by meaning (the setting), or null
    /// for "the first that can".
    pub meaning_choice: Option<String>,
}

fn invalid(message: impl Into<String>, field: &str) -> AppError {
    AppError::new(ErrorCode::TaggerInvalid, message)
        .with_details(serde_json::json!({ "field": field }))
}

/// A new tagger id that is not in `taken`: `t-` and 12 hex digits. It can
/// never be one of the fixed ids.
pub fn new_id(taken: &[Tagger]) -> String {
    loop {
        let hex = uuid::Uuid::new_v4().simple().to_string();
        let id = format!("t-{}", &hex[..12]);
        if !taken.iter().any(|t| t.id == id) {
            return id;
        }
    }
}

/// The fixed id a new tagger takes when no tagger has it: a tagger that
/// does the job of one of earlier versions' parts reuses that part's
/// results in every album, with no new run.
pub fn fixed_id(
    method: Method,
    words: Option<WordList>,
    model: &ModelChoice,
) -> Option<&'static str> {
    match (method, words_for(words, model)) {
        (Method::Describe, _) => Some(DESCRIBE_ID),
        (Method::FindFaces, _) => Some(FACES_ID),
        (Method::MatchWords, Some(WordList::Keywords)) => Some(KEYWORDS_ID),
        (Method::Classify, _) | (Method::MatchWords, Some(WordList::Species)) => Some(SPECIES_ID),
        _ => None,
    }
}

/// The word list a Match words tagger uses on `model`: its own choice, or
/// the model's kind of list.
pub fn words_for(words: Option<WordList>, model: &ModelChoice) -> Option<WordList> {
    if model.method != Method::MatchWords {
        return None;
    }
    words.or(Some(if model.family == Family::ClipSpecies {
        WordList::Species
    } else {
        WordList::Keywords
    }))
}

/// Whether `model` can use `list`. Every CLIP model, built in or a CLIP
/// species model, takes every list: its text encoder embeds the list the
/// first time a tagger uses it, and the list is cached (issue 290).
fn list_fits(model: &ModelChoice, _list: WordList) -> bool {
    match model.family {
        Family::Clip | Family::ClipSpecies | Family::Fake => true,
        Family::Florence2
        | Family::Classifier
        | Family::Detector
        | Family::Yunet
        | Family::Program => false,
    }
}

/// A word made fit for an own list: trimmed, spaces collapsed, lower case.
pub fn clean_word(word: &str) -> String {
    word.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Checks a draft against the catalogue and the rest of the list
/// (`others`: every tagger but the one being changed), and answers it made
/// tidy: the name trimmed, own words cleaned and without repeats.
///
/// # Errors
///
/// `tagger_invalid` with `details.field` (`name`, `model`, `words`,
/// `program`, `time_limit`, `threshold`, `max_labels`).
pub fn check(
    draft: &TaggerDraft,
    others: &[Tagger],
    catalogue: &Catalogue,
) -> Result<TaggerDraft, AppError> {
    let name = draft.name.trim().to_owned();
    if name.is_empty() {
        return Err(invalid(words::TAGGER_NAME_EMPTY, "name"));
    }
    if name.chars().count() > MAX_NAME {
        return Err(invalid(words::TAGGER_NAME_LONG, "name"));
    }
    if name.contains([':', '"']) || name.chars().any(char::is_control) {
        return Err(invalid(words::TAGGER_NAME_CHARACTERS, "name"));
    }
    let lower = name.to_lowercase();
    if crate::query::parse::KEYS.contains(&lower.as_str()) {
        return Err(invalid(words::tagger_name_reserved(&name), "name"));
    }
    if others.iter().any(|t| t.name.to_lowercase() == lower) {
        return Err(invalid(words::tagger_name_taken(&name), "name"));
    }
    if draft.method == Method::LocalProgram {
        return check_program(name, draft);
    }
    let model = draft
        .model_id
        .as_deref()
        .and_then(|id| catalogue.get(id))
        .filter(|m| m.method == draft.method)
        .ok_or_else(|| invalid(words::TAGGER_MODEL_WRONG, "model"))?;
    let mut options = draft.options.clone();
    if draft.method == Method::MatchWords {
        let list = words_for(options.words, model).unwrap_or(WordList::Keywords);
        if !list_fits(model, list) {
            return Err(invalid(words::TAGGER_WORDS_WRONG, "words"));
        }
    } else {
        options.words = None;
    }
    if draft.method != Method::Classify {
        options.look_closer = false;
    }
    options.program = None;
    options.time_limit = None;
    let mut own: Vec<String> = Vec::new();
    for w in &options.own_words {
        let w = clean_word(w);
        if !w.is_empty() && !own.contains(&w) {
            own.push(w.chars().take(MAX_WORD).collect());
        }
    }
    if options.words == Some(WordList::Own) {
        if own.is_empty() {
            return Err(invalid(words::TAGGER_WORDS_EMPTY, "words"));
        }
        if own.len() > MAX_OWN_WORDS {
            return Err(invalid(words::TAGGER_WORDS_MANY, "words"));
        }
    }
    options.own_words = own;
    check_numbers(&options)?;
    Ok(TaggerDraft {
        name,
        method: draft.method,
        model_id: Some(model.id.to_owned()),
        options,
    })
}

/// The threshold and the most labels, shared by every method but Describe.
fn check_numbers(options: &TaggerOptions) -> Result<(), AppError> {
    if options
        .threshold
        .is_some_and(|t| !(t.is_finite() && t > 0.0 && t <= 1.0))
    {
        return Err(invalid(words::TAGGER_THRESHOLD, "threshold"));
    }
    if options.max_labels.is_some_and(|n| n == 0 || n > MAX_LABELS) {
        return Err(invalid(words::TAGGER_MAX_LABELS, "max_labels"));
    }
    Ok(())
}

/// A Local program draft (docs/07-tagging.md, "Local program"): a command
/// or a loopback address, a time limit, and the numbers. It has no model
/// and no word list.
fn check_program(name: String, draft: &TaggerDraft) -> Result<TaggerDraft, AppError> {
    let program = draft
        .options
        .program
        .as_ref()
        .ok_or_else(|| invalid(words::PROGRAM_NEEDED, "program"))?;
    let program = local::check(program).map_err(|m| invalid(m, "program"))?;
    if draft
        .options
        .time_limit
        .is_some_and(|s| s == 0 || s > local::MAX_TIME_LIMIT)
    {
        return Err(invalid(words::PROGRAM_TIME_LIMIT, "time_limit"));
    }
    let options = TaggerOptions {
        words: None,
        own_words: Vec::new(),
        threshold: draft.options.threshold,
        max_labels: draft.options.max_labels,
        program: Some(program),
        time_limit: draft.options.time_limit,
        look_closer: false,
    };
    check_numbers(&options)?;
    Ok(TaggerDraft {
        name,
        method: Method::LocalProgram,
        model_id: None,
        options,
    })
}

/// The list read from the setting's stored value: a tagger that cannot be
/// read, or whose id repeats, is dropped and the rest are kept.
pub fn from_value(value: &Value) -> Vec<Tagger> {
    let mut out: Vec<Tagger> = Vec::new();
    for v in value.as_array().into_iter().flatten() {
        if let Ok(mut t) = serde_json::from_value::<Tagger>(v.clone())
            && !t.id.is_empty()
            && t.id != COLOUR_ID
            && !out.iter().any(|o| o.id == t.id)
        {
            // The face model of test build 0.2.23, which could not compare.
            if t.model_id.as_deref() == Some("yunet-2023mar") {
                t.model_id = Some("yunet-sface".into());
            }
            out.push(t);
        }
    }
    out
}

/// The settings check of `tagging.taggers`: a list of taggers with unique,
/// non-empty ids and names. The catalogue checks are the service's.
pub fn valid_list(v: &Value) -> bool {
    let Some(list) = v.as_array() else {
        return false;
    };
    let taggers = from_value(v);
    taggers.len() == list.len()
        && taggers.iter().enumerate().all(|(i, t)| {
            !t.name.trim().is_empty()
                && !taggers[..i]
                    .iter()
                    .any(|o| o.name.to_lowercase() == t.name.to_lowercase())
        })
}

/// The hash of the options a tagger's rows are made with (docs/07-tagging.md,
/// "Taggers"; issue 289), kept in `tags.options_hash`. A row whose hash is
/// not the tagger's is made again. It covers what changes the results: the
/// word list (the one in use, so a missing list and the model's own agree),
/// the own words, the threshold, the most labels, the program and Look
/// closer. The
/// name, the pause, the model (part of the row's key) and the time limit are
/// left out. The values are hashed as saved, not as their defaults, so a
/// later version with other defaults does not tag everything again. 16 hex
/// digits of SHA-256.
pub fn options_hash(t: &Tagger, model: &ModelChoice) -> String {
    use sha2::{Digest, Sha256};
    let o = &t.options;
    let words = words_for(o.words, model);
    // Arrays, not objects: the text must not depend on how a map orders
    // its keys.
    let program = o.program.as_ref().map(|p| match p {
        Program::Command { program, args } => serde_json::json!(["command", program, args]),
        Program::Endpoint { url, body } => serde_json::json!(["endpoint", url, body]),
    });
    let own: &[String] = if words == Some(WordList::Own) {
        &o.own_words
    } else {
        &[]
    };
    let mut input = serde_json::json!([words, own, o.threshold, o.max_labels, program]);
    // Added in issue 310: only when on, so other taggers keep their hash.
    if o.look_closer
        && let Some(list) = input.as_array_mut()
    {
        list.push(serde_json::json!("look_closer"));
    }
    let digest = Sha256::digest(input.to_string().as_bytes());
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// How a tagger keeps labels on `model` (docs/07-tagging.md, "Taggers"):
/// its own threshold and most labels, else the defaults of its method and
/// list, which are those of earlier versions' parts.
pub fn scoring(t: &Tagger, model: &ModelChoice) -> Scoring {
    if t.method == Method::LocalProgram {
        return local::scoring(t.options.threshold, t.options.max_labels);
    }
    // A model's thresholds are those of its own list: a built-in CLIP
    // model's are for the keywords, a species model's for the species.
    // Another list takes that list's defaults (issue 290).
    let own_list = |list: WordList| words_for(None, model) == Some(list);
    let (threshold, floor, max) = match (t.method, words_for(t.options.words, model)) {
        (Method::Detect, _) => (super::detect::THRESHOLD, None, super::detect::MAX_OBJECTS),
        (Method::FindFaces, _) => (super::yunet::THRESHOLD, None, super::yunet::MAX_FACES),
        (Method::MatchWords, Some(WordList::Keywords)) => (
            model
                .keyword_threshold
                .filter(|_| own_list(WordList::Keywords))
                .unwrap_or(KEYWORD_THRESHOLD),
            None,
            MAX_KEYWORDS,
        ),
        (Method::MatchWords, Some(WordList::Species)) if model.family == Family::Clip => (
            CLIP_SPECIES_SHARE,
            Some(clip_species_floor(model)),
            classify::MAX_SPECIES,
        ),
        (Method::MatchWords, Some(WordList::Species)) => (
            model.keyword_threshold.unwrap_or(zeroshot::SHARE_THRESHOLD),
            Some(model.meaning_threshold.unwrap_or(zeroshot::COSINE_FLOOR)),
            classify::MAX_SPECIES,
        ),
        (Method::MatchWords, _) => (
            OWN_THRESHOLD,
            Some(model.meaning_threshold.unwrap_or(zeroshot::COSINE_FLOOR)),
            OWN_MAX,
        ),
        _ => (
            model
                .keyword_threshold
                .unwrap_or(classify::SPECIES_THRESHOLD),
            None,
            classify::MAX_SPECIES,
        ),
    };
    Scoring {
        threshold: t.options.threshold.unwrap_or(threshold),
        floor,
        max: t.options.max_labels.map_or(max, |n| n as usize),
        closer: t.method == Method::Classify && t.options.look_closer,
    }
}

/// The smallest softmax share a species needs on a built-in CLIP model
/// (issue 290). On photos with no bird or insect CLIP base gave its best
/// species at most 0.004 of the share over the 31,344 names; a general
/// model spreads a real match over look-alike species more than BioCLIP
/// does, so this is lower than BioCLIP's 0.25.
pub const CLIP_SPECIES_SHARE: f32 = 0.10;

/// The smallest cosine a species needs on a built-in CLIP model (issue
/// 290): 0.03 above the model's meaning threshold (CLIP base 0.30, large
/// 0.27). On photos with no bird or insect CLIP base's best species had
/// a cosine of 0.248 to 0.280.
fn clip_species_floor(model: &ModelChoice) -> f32 {
    model
        .meaning_threshold
        .unwrap_or(zeroshot::COSINE_FLOOR - 0.03)
        + 0.03
}

/// The default threshold of the keyword list, for a model that names none.
pub const KEYWORD_THRESHOLD: f32 = 0.05;
/// The default threshold of an own word list: a word needs a quarter of
/// the softmax share among the list.
pub const OWN_THRESHOLD: f32 = 0.25;
/// The default most labels of an own word list.
pub const OWN_MAX: usize = 5;

/// The settings of earlier versions: the chosen model of each part.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OldChoice {
    pub describe: Option<String>,
    pub keywords: Option<String>,
    pub species: Option<String>,
}

/// The list made from earlier versions' settings: "Description",
/// "Keywords" and "Species", each only when its part was on and its model
/// is still in the catalogue (a removed custom model gives no tagger). The
/// ids are the part names, so every album's results keep belonging to them.
pub fn upgrade(old: &OldChoice, catalogue: &Catalogue) -> Vec<Tagger> {
    let mut out = Vec::new();
    for (id, name, chosen) in [
        (DESCRIBE_ID, words::DEFAULT_DESCRIBE_NAME, &old.describe),
        (KEYWORDS_ID, words::DEFAULT_KEYWORDS_NAME, &old.keywords),
        (SPECIES_ID, words::DEFAULT_SPECIES_NAME, &old.species),
    ] {
        let Some(model) = chosen.as_deref().and_then(|m| catalogue.get(m)) else {
            continue;
        };
        out.push(Tagger {
            id: id.to_owned(),
            name: name.to_owned(),
            method: model.method,
            model_id: Some(model.id.to_owned()),
            options: TaggerOptions::default(),
            paused: false,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tagging::fake;
    use serde_json::json;

    fn draft(name: &str, method: Method, model: &str) -> TaggerDraft {
        TaggerDraft {
            name: name.into(),
            method,
            model_id: Some(model.into()),
            options: TaggerOptions::default(),
        }
    }

    fn tagger(id: &str, name: &str) -> Tagger {
        Tagger {
            id: id.into(),
            name: name.into(),
            method: Method::Describe,
            model_id: Some("fake-describe-small".into()),
            options: TaggerOptions::default(),
            paused: false,
        }
    }

    #[test]
    fn the_options_hash_follows_the_options_that_change_results() {
        let cat = fake::catalogue();
        let model = cat.get("fake-describe-small").unwrap();
        let t = tagger("describe", "Description");
        let h = options_hash(&t, model);
        assert_eq!(
            h, "f83bcb2b70910f70",
            "pinned: a change re-tags every album"
        );
        let renamed = Tagger {
            name: "Other".into(),
            paused: true,
            ..t.clone()
        };
        assert_eq!(
            options_hash(&renamed, model),
            h,
            "name and pause do not count"
        );
        let mut slower = t.clone();
        slower.options.time_limit = Some(120);
        assert_eq!(
            options_hash(&slower, model),
            h,
            "the time limit does not count"
        );
        let mut stricter = t.clone();
        stricter.options.threshold = Some(0.5);
        assert_ne!(options_hash(&stricter, model), h);
        let mut closer = t.clone();
        closer.options.look_closer = true;
        assert_ne!(options_hash(&closer, model), h, "Look closer counts");
        let mut fewer = t.clone();
        fewer.options.max_labels = Some(2);
        assert_ne!(options_hash(&fewer, model), h);
        assert_ne!(options_hash(&fewer, model), options_hash(&stricter, model));
    }

    #[test]
    fn the_options_hash_reads_the_word_list_in_use() {
        let cat = fake::catalogue();
        let model = cat
            .all()
            .iter()
            .find(|m| {
                m.method == Method::MatchWords && words_for(None, m) == Some(WordList::Keywords)
            })
            .unwrap();
        let mut t = tagger("keywords", "Keywords");
        t.method = Method::MatchWords;
        t.model_id = Some(model.id.into());
        let h = options_hash(&t, model);
        t.options.words = Some(WordList::Keywords);
        assert_eq!(
            options_hash(&t, model),
            h,
            "no list is the model's own list"
        );
        t.options.own_words = vec!["boat".into()];
        assert_eq!(
            options_hash(&t, model),
            h,
            "own words count only with the own list"
        );
        t.options.words = Some(WordList::Own);
        let own = options_hash(&t, model);
        assert_ne!(own, h);
        t.options.own_words.push("lake".into());
        assert_ne!(options_hash(&t, model), own);
    }

    #[test]
    fn earlier_settings_become_the_three_default_taggers() {
        let cat = fake::catalogue();
        let list = upgrade(
            &OldChoice {
                describe: Some("fake-describe-small".into()),
                keywords: Some("fake-keywords-large".into()),
                species: Some("gone-custom-model".into()),
            },
            &cat,
        );
        let got: Vec<_> = list
            .iter()
            .map(|t| {
                (
                    t.id.as_str(),
                    t.name.as_str(),
                    t.method,
                    t.model_id.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (
                    "describe",
                    "Description",
                    Method::Describe,
                    Some("fake-describe-small")
                ),
                (
                    "keywords",
                    "Keywords",
                    Method::MatchWords,
                    Some("fake-keywords-large")
                ),
            ],
            "a model no longer in the catalogue gives no tagger"
        );
        assert!(
            upgrade(&OldChoice::default(), &cat).is_empty(),
            "all Off: none"
        );
        let real = Catalogue::real();
        let words = upgrade(
            &OldChoice {
                keywords: Some("clip-base-q8".into()),
                ..OldChoice::default()
            },
            &real,
        );
        assert_eq!(
            words_for(words[0].options.words, real.get("clip-base-q8").unwrap()),
            Some(WordList::Keywords)
        );
    }

    #[test]
    fn new_ids_are_never_the_fixed_ones() {
        let id = new_id(&[]);
        assert!(id.starts_with("t-") && id.len() == 14, "{id}");
        assert!(id[2..].bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(new_id(&[]), id);
    }

    #[test]
    fn every_search_key_is_refused_as_a_name_in_any_case() {
        // `<tagger name>:value` (issue 285) must never read as a filter.
        let cat = fake::catalogue();
        for key in crate::query::parse::KEYS {
            for name in [key.to_owned(), key.to_uppercase(), format!(" {key} ")] {
                let e = check(
                    &draft(&name, Method::Describe, "fake-describe-small"),
                    &[],
                    &cat,
                )
                .unwrap_err();
                assert_eq!(e.details.unwrap()["field"], "name", "{name}");
            }
        }
        assert!(
            check(
                &draft("Tags", Method::Describe, "fake-describe-small"),
                &[],
                &cat
            )
            .is_ok()
        );
    }

    #[test]
    fn a_draft_is_checked_and_tidied() {
        let cat = fake::catalogue();
        let others = [tagger("describe", "Description")];
        let ok = check(
            &draft("  Birds ", Method::Describe, "fake-describe-large"),
            &others,
            &cat,
        )
        .unwrap();
        assert_eq!(ok.name, "Birds");
        let code = |d: &TaggerDraft| {
            check(d, &others, &cat).unwrap_err().details.unwrap()["field"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(
            code(&draft(" ", Method::Describe, "fake-describe-small")),
            "name"
        );
        assert_eq!(
            code(&draft(
                "description",
                Method::Describe,
                "fake-describe-small"
            )),
            "name"
        );
        assert_eq!(
            code(&draft("Tag", Method::Describe, "fake-describe-small")),
            "name"
        );
        assert_eq!(
            code(&draft("a:b", Method::Describe, "fake-describe-small")),
            "name"
        );
        assert_eq!(
            code(&draft(
                &"x".repeat(61),
                Method::Describe,
                "fake-describe-small"
            )),
            "name"
        );
        assert_eq!(
            code(&draft("Run", Method::LocalProgram, "fake-describe-small")),
            "program",
            "a Local program needs its command or address"
        );
        assert_eq!(
            code(&draft("Words", Method::MatchWords, "fake-describe-small")),
            "model"
        );
        assert_eq!(code(&draft("Words", Method::MatchWords, "nope")), "model");
        let mut own = draft("Mine", Method::MatchWords, "fake-keywords-small");
        own.options.words = Some(WordList::Own);
        assert_eq!(code(&own), "words", "an own list needs words");
        own.options.own_words = vec!["  Receipt ".into(), "receipt".into(), "White  board".into()];
        assert_eq!(
            check(&own, &others, &cat).unwrap().options.own_words,
            ["receipt", "white board"]
        );
        own.options.threshold = Some(0.0);
        assert_eq!(code(&own), "threshold");
        own.options.threshold = Some(0.5);
        own.options.max_labels = Some(0);
        assert_eq!(code(&own), "max_labels");
    }

    #[test]
    fn every_clip_model_takes_every_word_list() {
        let real = Catalogue::real();
        let clip = real.get("clip-base-q8").unwrap();
        let mut species = *clip;
        species.family = Family::ClipSpecies;
        species.dim = None;
        species.keyword_threshold = Some(zeroshot::SHARE_THRESHOLD);
        species.meaning_threshold = Some(zeroshot::COSINE_FLOOR);
        for m in [clip, &species] {
            for list in [WordList::Keywords, WordList::Species, WordList::Own] {
                assert!(list_fits(m, list), "{:?} {list:?}", m.family);
            }
        }
        // Both keep vectors for search by meaning; a species model's
        // length is known only once it loads.
        assert!(clip.makes_vectors() && species.makes_vectors());
        let describe = real.get("florence2-base-q8").unwrap();
        assert!(!list_fits(describe, WordList::Keywords));
        assert!(!describe.makes_vectors());
        let mut d = draft("Species", Method::MatchWords, "clip-base-q8");
        d.options.words = Some(WordList::Species);
        let ok = check(&d, &[], &real).unwrap();
        assert_eq!(ok.options.words, Some(WordList::Species));
    }

    #[test]
    fn another_list_takes_that_lists_defaults() {
        let real = Catalogue::real();
        let clip = real.get("clip-base-q8").unwrap();
        let mut species = *clip;
        species.family = Family::ClipSpecies;
        species.dim = None;
        species.keyword_threshold = Some(zeroshot::SHARE_THRESHOLD);
        species.meaning_threshold = Some(zeroshot::COSINE_FLOOR);
        let tagger = |words| Tagger {
            id: "t-1".into(),
            name: "T".into(),
            method: Method::MatchWords,
            model_id: Some("m".into()),
            options: TaggerOptions {
                words: Some(words),
                ..TaggerOptions::default()
            },
            paused: false,
        };
        let s = |m: &ModelChoice, w| {
            let s = scoring(&tagger(w), m);
            (s.threshold, s.floor, s.max)
        };
        // Each model's own list, as before.
        assert_eq!(s(clip, WordList::Keywords), (0.05, None, MAX_KEYWORDS));
        assert_eq!(s(&species, WordList::Species), (0.25, Some(0.30), 3));
        // The keyword list on a species model: the keyword list's.
        assert_eq!(s(&species, WordList::Keywords), (0.05, None, MAX_KEYWORDS));
        // The species list on CLIP: its own share, and a cosine above
        // CLIP's own for a text that matches.
        let (share, floor, max) = s(clip, WordList::Species);
        assert_eq!((share, max), (CLIP_SPECIES_SHARE, 3));
        assert!((floor.unwrap() - 0.30).abs() < 1e-6, "{floor:?}");
        // Own words: the model's floor either way.
        assert_eq!(s(clip, WordList::Own), (0.25, Some(0.27), 5));
        assert_eq!(s(&species, WordList::Own), (0.25, Some(0.30), 5));
    }

    #[test]
    fn the_stored_list_drops_what_it_cannot_read() {
        let v = json!([
            { "id": "describe", "name": "Description", "method": "describe", "model_id": "m" },
            { "id": "describe", "name": "Again", "method": "describe", "model_id": "m" },
            { "id": "t-1", "name": "Odd", "method": "dance", "model_id": "m" },
            { "id": "t-2", "name": "Mine", "method": "match_words", "model_id": "m",
              "options": { "words": "own", "own_words": ["receipt"] }, "paused": true },
        ]);
        let list = from_value(&v);
        assert_eq!(list.len(), 2);
        assert!(list[1].paused);
        assert!(!valid_list(&v));
        assert!(valid_list(&json!([])));
        assert!(valid_list(&serde_json::to_value(&list).unwrap()));
    }

    #[test]
    fn a_local_program_is_checked_without_a_model() {
        let cat = fake::catalogue();
        let mut d = draft("Mine", Method::LocalProgram, "fake-describe-small");
        d.options.words = Some(WordList::Own);
        d.options.own_words = vec!["x".into()];
        d.options.program = Some(Program::Endpoint {
            url: "localhost:11434/api/generate".into(),
            body: None,
        });
        let ok = check(&d, &[], &cat).unwrap();
        assert_eq!(ok.model_id, None, "no model is kept");
        assert_eq!(ok.options.words, None);
        assert!(ok.options.own_words.is_empty());
        assert_eq!(
            ok.options.program,
            Some(Program::Endpoint {
                url: "http://localhost:11434/api/generate".into(),
                body: None
            })
        );
        // Rename sends the whole draft back: it passes again.
        assert_eq!(check(&ok, &[], &cat).unwrap(), ok);
        let field = |d: &TaggerDraft| {
            check(d, &[], &cat).unwrap_err().details.unwrap()["field"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let mut far = ok.clone();
        far.options.program = Some(Program::Endpoint {
            url: "http://example.com/tag".into(),
            body: None,
        });
        assert_eq!(field(&far), "program");
        let mut slow = ok.clone();
        slow.options.time_limit = Some(601);
        assert_eq!(field(&slow), "time_limit");
        let mut many = ok.clone();
        many.options.max_labels = Some(0);
        assert_eq!(field(&many), "max_labels");
        // Another method drops a program's options.
        let mut back = draft("Back", Method::Describe, "fake-describe-small");
        back.options = ok.options.clone();
        let other = check(&back, &[], &cat).unwrap();
        assert_eq!(
            (other.options.program, other.options.time_limit),
            (None, None)
        );
    }

    #[test]
    fn a_tagger_doing_an_old_part_takes_its_fixed_id() {
        let cat = fake::catalogue();
        let d = cat.get("fake-describe-small").unwrap();
        let k = cat.get("fake-keywords-small").unwrap();
        assert_eq!(fixed_id(Method::Describe, None, d), Some(DESCRIBE_ID));
        assert_eq!(fixed_id(Method::MatchWords, None, k), Some(KEYWORDS_ID));
        assert_eq!(fixed_id(Method::MatchWords, Some(WordList::Own), k), None);
    }
}
