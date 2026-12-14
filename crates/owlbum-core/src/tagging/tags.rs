//! What the details panel shows of one photo's tags (docs/07-tagging.md,
//! "A section for each tagger"): the `PhotoTags` shape and how Rust fills
//! it from the photo's `tags` rows and this computer's tagger list. Each
//! tagger with something to show gets its own section (issue 285).

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::catalogue::{Catalogue, Method};
use super::local;
use super::results::{KeywordScore, ObjectCount};
use super::store::{self, Status, TagRow};
use super::tagger::Tagger;
use crate::album::sqlite_error;
use crate::error::AppResult;
use crate::regions::{Found, Kind};
use crate::text;

/// Where a photo, or one tagger's work on it, is with tagging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TagsState {
    /// No tagger, and no done row (for the photo as a whole only).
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
    /// The photo as a whole: off, waiting while any tagger has no row,
    /// failed while any tagger's row is failed, else done.
    pub state: TagsState,
    /// The photo's colour keyword ("blue"), from its analysis rather than a
    /// model, so it is there with tagging off (owner's feedback on 0.2.0,
    /// issue 236); null when no colour covers most of the picture. The
    /// Photo section shows it.
    pub colour: Option<String>,
    /// One entry per tagger section: this computer's taggers in list order,
    /// then the taggers whose results the album holds but this computer
    /// does not have.
    pub taggers: Vec<TaggerTags>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub manual_regions: Option<Vec<ObjectRegion>>,
    /// The faces in the photo, named ones first (issues 330 and 338). One
    /// with a `source` was found by that tagger and can be named; its label
    /// is empty until then. One without is named in the file, and cannot
    /// be changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub faces: Option<Vec<ObjectRegion>>,
}

/// An object box in upright photo fractions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ObjectRegion {
    #[ts(type = "number")]
    pub id: i64,
    pub label: String,
    pub score: Option<f32>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// The part of the photo Look closer gave the label from, not where an
    /// object is. It cannot be corrected. Absent means false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub part: bool,
    /// A person said the box is right, or drew it (issue 354). Absent means
    /// false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub checked: bool,
    /// The tagger that found a box a person said is right. Such a box can
    /// go back to unchecked; one a person drew has no tagger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source: Option<String>,
}

/// One tagger's section of the details panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct TaggerTags {
    /// The tagger's id: the section's id is `tagger:{id}`.
    pub id: String,
    /// This computer's name for the tagger, or, for a tagger it does not
    /// have, the name stored with the results.
    pub name: String,
    /// Waiting (no row of its chosen model yet), failed (that row is
    /// failed) or done.
    pub state: TagsState,
    pub description: Option<String>,
    /// The label of the model that produced the displayed result.
    pub written_by: Option<String>,
    /// Its labels (keywords, species, classes), best first, lower case.
    pub labels: Vec<String>,
    pub objects: Vec<ObjectCount>,
    /// Regions from the same stored result as the displayed labels and counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub regions: Option<Vec<ObjectRegion>>,
    /// The failed row's message, when the state is failed.
    pub error: Option<String>,
    /// The displayed output can be generated again by its active tagger;
    /// false when the tagger is unavailable or the album is view-only.
    pub can_regenerate: bool,
    /// The label of the tagger's model while it has no row yet ("Waiting
    /// for {label}").
    pub waiting_for: Option<String>,
}

/// What [`photo_tags`] needs to know about this computer.
#[derive(Debug, Clone)]
pub struct TagsContext<'a> {
    pub catalogue: Catalogue,
    /// The tagger list, in order (the settings).
    pub taggers: &'a [Tagger],
    /// The active taggers and their models: chosen, installed and
    /// working.
    pub active_taggers: Vec<(String, String)>,
    pub view_only: bool,
}

/// Whether a section would show anything of a done row.
fn has_content(r: &TagRow) -> bool {
    r.description.is_some() || !r.objects.is_empty() || !r.keywords.is_empty()
}

/// A row's labels, best score first, lower case, each once.
fn labels(keywords: &[KeywordScore]) -> Vec<String> {
    let mut sorted: Vec<&KeywordScore> = keywords.iter().collect();
    sorted.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut out: Vec<String> = Vec::new();
    for k in sorted {
        let l = k.label.to_lowercase();
        if !out.contains(&l) {
            out.push(l);
        }
    }
    out
}

/// The model a tagger's rows are kept under: a Local program has none, and
/// its rows have the stand-in's id.
fn model_of(t: &Tagger) -> Option<&str> {
    if t.method == Method::LocalProgram {
        Some(local::MODEL.id)
    } else {
        t.model_id.as_deref()
    }
}

/// Fills `PhotoTags` for one photo by the table under "How Rust fills it".
/// A tagger of the list that runs shows its row for its chosen model, or
/// else its newest done row of any model; any other tagger shows its
/// newest done row. A tagger that runs has a section while it waits or
/// failed; otherwise a section needs something to show.
pub fn photo_tags(conn: &Connection, id: i64, cx: &TagsContext<'_>) -> AppResult<PhotoTags> {
    let label = |model: &str| {
        if model == local::MODEL.id {
            return local::MODEL.label.to_owned();
        }
        cx.catalogue
            .get(model)
            .map_or_else(|| model.to_owned(), |m| m.label.to_owned())
    };
    let rows = store::rows(conn, id)?;
    let chosen = |t: &Tagger| !t.paused && model_of(t).is_some();
    let chosen_row = |t: &Tagger| {
        rows.iter()
            .find(|r| r.tagger == t.id && Some(r.model_id.as_str()) == model_of(t))
    };
    let newest_done = |tagger: &str| {
        rows.iter()
            .find(|r| r.tagger == tagger && r.status == Status::Done)
    };
    let photo = id;
    let faces = std::cell::RefCell::new(Vec::new());
    let section =
        |id: &str, name: &str, state: TagsState, shown: Option<&TagRow>| -> AppResult<TaggerTags> {
            let shown = shown.filter(|r| r.status == Status::Done);
            let boxes = match shown {
                Some(row) => {
                    crate::regions::found_with_ids(conn, photo, (&row.tagger, &row.model_id))?
                }
                None => Vec::new(),
            };
            let (here, others): (Vec<_>, Vec<_>) = boxes
                .into_iter()
                .partition(|(_, found)| found.kind == Kind::Face);
            let region = |(id, found): (i64, Found)| ObjectRegion {
                id,
                label: found.label,
                score: found.score,
                x: found.at.x,
                y: found.at.y,
                w: found.at.w,
                h: found.at.h,
                part: found.kind == Kind::Part,
                checked: false,
                source: None,
            };
            // Faces are shown together, whoever found them.
            faces
                .borrow_mut()
                .extend(here.into_iter().map(|f| ObjectRegion {
                    source: shown.map(|r| r.tagger.clone()),
                    ..region(f)
                }));
            let regions = match shown {
                Some(row) if !row.objects.is_empty() || !others.is_empty() => {
                    Some(others.into_iter().map(region).collect())
                }
                _ => None,
            };
            Ok(TaggerTags {
                id: id.to_owned(),
                name: name.to_owned(),
                state,
                description: shown.and_then(|r| r.description.clone()),
                written_by: shown.map(|r| label(&r.model_id)),
                labels: shown.map(|r| labels(&r.keywords)).unwrap_or_default(),
                objects: match shown {
                    Some(r) => {
                        crate::regions::counted(conn, photo, (&r.tagger, &r.model_id), &r.objects)?
                    }
                    None => Vec::new(),
                },
                regions,
                error: None,
                can_regenerate: !cx.view_only
                    && shown.is_some_and(|r| cx.active_taggers.iter().any(|(t, _)| *t == r.tagger)),
                waiting_for: None,
            })
        };

    let mut sections: Vec<TaggerTags> = Vec::new();
    let mut any_chosen = false;
    for t in cx.taggers {
        if chosen(t) {
            any_chosen = true;
            match chosen_row(t) {
                Some(r) if r.status == Status::Done => {
                    if has_content(r) {
                        sections.push(section(&t.id, &t.name, TagsState::Done, Some(r))?);
                    }
                }
                Some(r) => {
                    let mut s = section(&t.id, &t.name, TagsState::Failed, newest_done(&t.id))?;
                    s.error.clone_from(&r.error);
                    sections.push(s);
                }
                None => {
                    let mut s = section(&t.id, &t.name, TagsState::Waiting, newest_done(&t.id))?;
                    s.waiting_for = model_of(t).map(label);
                    sections.push(s);
                }
            }
        } else if let Some(r) = newest_done(&t.id).filter(|r| has_content(r)) {
            sections.push(section(&t.id, &t.name, TagsState::Done, Some(r))?);
        }
    }
    // Taggers this computer does not have, under their stored names.
    let mut others: Vec<&str> = Vec::new();
    for r in &rows {
        if !cx.taggers.iter().any(|t| t.id == r.tagger) && !others.contains(&r.tagger.as_str()) {
            others.push(&r.tagger);
        }
    }
    for o in others {
        if let Some(r) = newest_done(o).filter(|r| has_content(r)) {
            sections.push(section(o, &r.tagger_name, TagsState::Done, Some(r))?);
        }
    }

    let any_done = rows.iter().any(|r| r.status == Status::Done);
    let state = if !any_chosen && !any_done {
        TagsState::Off
    } else if sections.iter().any(|s| s.state == TagsState::Waiting) {
        TagsState::Waiting
    } else if sections.iter().any(|s| s.state == TagsState::Failed) {
        TagsState::Failed
    } else {
        TagsState::Done
    };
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
        colour: colour.map(str::to_owned),
        taggers: sections,
        manual_regions: crate::regions::corrections::visible(conn, photo)?,
        faces: crate::regions::faces::visible(conn, photo, faces.into_inner())?,
    })
}
