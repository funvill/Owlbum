//! What the details panel shows of one photo's tags (docs/07-tagging.md,
//! "\"What's in it\" in the details panel"): the `PhotoTags` shape and how
//! Rust fills it from the photo's `tags` rows and this computer's tagger
//! list. The shape keeps the three groups of earlier versions; the page's
//! tagger-by-tagger view is issue 285.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::catalogue::{Catalogue, Method};
use super::results::{KeywordScore, ObjectCount};
use super::store::{self, Status, TagRow};
use super::tagger::{self, Tagger, WordList};
use crate::album::sqlite_error;
use crate::error::AppResult;
use crate::text;

/// Where a photo is with tagging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TagsState {
    /// No tagger, and no done row.
    Off,
    /// A tagger has no row for the photo yet.
    Waiting,
    /// A tagger's row is failed.
    Failed,
    Done,
}

/// One photo's tags as the details panel shows them. Vectors are never
/// sent to the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct PhotoTags {
    pub state: TagsState,
    pub description: Option<String>,
    /// The label of the model that wrote the description.
    pub written_by: Option<String>,
    /// Labels only, at most 12, best first, lower case: those of every
    /// Match words tagger but a species list's.
    pub keywords: Vec<String>,
    /// The photo's colour keyword ("blue"), from its analysis rather than a
    /// model, so it is there with tagging off (owner's feedback on 0.2.0,
    /// issue 236); null when no colour covers most of the picture.
    pub colour: Option<String>,
    pub objects: Vec<ObjectCount>,
    /// Species from the first Classify tagger or species-list tagger, best
    /// first, lower case (docs/07-tagging.md, "Custom models").
    pub species: Vec<String>,
    /// The first failed row's message, when the state is failed.
    pub error: Option<String>,
    pub can_regenerate: bool,
    /// The model label of the first tagger with no row yet, while waiting
    /// ("Waiting for {label}").
    pub waiting_for: Option<String>,
}

/// What [`photo_tags`] needs to know about this computer.
#[derive(Debug, Clone, Copy)]
pub struct TagsContext<'a> {
    pub catalogue: Catalogue,
    /// The tagger list, in order (the settings).
    pub taggers: &'a [Tagger],
    /// The active describe tagger and its model: chosen, installed and
    /// working.
    pub active_describe: Option<(&'a str, &'a str)>,
    pub view_only: bool,
}

/// Which field of `PhotoTags` a tagger's rows fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    Describe,
    Keywords,
    Species,
}

/// What a tagger's rows fill: by its method for a tagger of the list; by
/// what the row holds for a tagger this computer does not have (its id
/// `species` for the species part of earlier versions).
fn shows(t: Option<&Tagger>, row: &TagRow, catalogue: &Catalogue) -> Shows {
    if let Some(t) = t {
        let model = t.model_id.as_deref().and_then(|m| catalogue.get(m));
        return match t.method {
            Method::Describe => Shows::Describe,
            Method::Classify => Shows::Species,
            Method::MatchWords
                if model.and_then(|m| tagger::words_for(t.options.words, m))
                    == Some(WordList::Species) =>
            {
                Shows::Species
            }
            _ => Shows::Keywords,
        };
    }
    if row.description.is_some() || !row.objects.is_empty() {
        Shows::Describe
    } else if row.tagger == tagger::SPECIES_ID {
        Shows::Species
    } else {
        Shows::Keywords
    }
}

/// Fills `PhotoTags` for one photo by the table under "How Rust fills it".
/// Each tagger shows its row for its chosen model, or else its newest done
/// row of any model; the taggers of the list come first, in order, then
/// those this computer does not have.
pub fn photo_tags(conn: &Connection, id: i64, cx: &TagsContext<'_>) -> AppResult<PhotoTags> {
    let label = |model: &str| {
        cx.catalogue
            .get(model)
            .map_or_else(|| model.to_owned(), |m| m.label.to_owned())
    };
    let rows = store::rows(conn, id)?;
    let chosen: Vec<&Tagger> = cx
        .taggers
        .iter()
        .filter(|t| !t.paused && t.model_id.is_some())
        .collect();
    let chosen_row = |t: &Tagger| {
        rows.iter()
            .find(|r| r.tagger == t.id && Some(r.model_id.as_str()) == t.model_id.as_deref())
    };
    let newest_done = |tagger: &str| {
        rows.iter()
            .find(|r| r.tagger == tagger && r.status == Status::Done)
    };
    // (tagger of the list, row shown), in order.
    let mut shown: Vec<(Option<&Tagger>, &TagRow)> = Vec::new();
    for t in cx.taggers {
        let row = if chosen.iter().any(|c| c.id == t.id) {
            chosen_row(t).or_else(|| newest_done(&t.id))
        } else {
            newest_done(&t.id)
        };
        if let Some(r) = row {
            shown.push((Some(t), r));
        }
    }
    let mut others: Vec<&str> = Vec::new();
    for r in &rows {
        if !cx.taggers.iter().any(|t| t.id == r.tagger) && !others.contains(&r.tagger.as_str()) {
            others.push(&r.tagger);
        }
    }
    for o in others {
        if let Some(r) = newest_done(o) {
            shown.push((None, r));
        }
    }

    let any_done = shown.iter().any(|(_, r)| r.status == Status::Done);
    let waiting_for = chosen
        .iter()
        .find(|t| chosen_row(t).is_none())
        .and_then(|t| t.model_id.as_deref())
        .map(label);
    let failed_row = chosen
        .iter()
        .filter_map(|t| chosen_row(t))
        .find(|r| r.status == Status::Failed);
    let state = if chosen.is_empty() && !any_done {
        TagsState::Off
    } else if waiting_for.is_some() {
        TagsState::Waiting
    } else if failed_row.is_some() {
        TagsState::Failed
    } else {
        TagsState::Done
    };
    let done: Vec<(Shows, &TagRow)> = shown
        .iter()
        .filter(|(_, r)| r.status == Status::Done)
        .map(|(t, r)| (shows(*t, r, &cx.catalogue), *r))
        .collect();
    let describe = done
        .iter()
        .find(|(s, r)| *s == Shows::Describe && r.description.is_some())
        .or_else(|| done.iter().find(|(s, _)| *s == Shows::Describe))
        .map(|(_, r)| *r);
    let mut keywords: Vec<&KeywordScore> = done
        .iter()
        .filter(|(s, _)| *s == Shows::Keywords)
        .flat_map(|(_, r)| &r.keywords)
        .collect();
    keywords.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut labels: Vec<String> = Vec::new();
    for k in keywords {
        let l = k.label.to_lowercase();
        if !labels.contains(&l) {
            labels.push(l);
        }
    }
    labels.truncate(super::results::MAX_KEYWORDS);
    let analysis: Option<String> = conn
        .query_row("SELECT analysis FROM photos WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()
        .map_err(sqlite_error(text::photo::READING_DETAIL))?
        .flatten();
    let colour = crate::organise::colour_word::word_of_analysis(analysis.as_deref());
    Ok(PhotoTags {
        state,
        description: describe.and_then(|r| r.description.clone()),
        written_by: describe
            .filter(|r| r.description.is_some())
            .map(|r| label(&r.model_id)),
        keywords: labels,
        colour: colour.map(str::to_owned),
        objects: describe.map(|r| r.objects.clone()).unwrap_or_default(),
        species: done
            .iter()
            .find(|(s, _)| *s == Shows::Species)
            .map(|(_, r)| r.keywords.iter().map(|k| k.label.to_lowercase()).collect())
            .unwrap_or_default(),
        error: if state == TagsState::Failed {
            failed_row.and_then(|r| r.error.clone())
        } else {
            None
        },
        can_regenerate: !cx.view_only
            && describe.is_some_and(|r| {
                Some((r.tagger.as_str(), r.model_id.as_str())) == cx.active_describe
            }),
        waiting_for: if state == TagsState::Waiting {
            waiting_for
        } else {
            None
        },
    })
}
