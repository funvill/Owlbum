//! The list of filters (docs/05-organising.md, "The list of filters").
//!
//! One place drives what the doc's table drives: which photos pass
//! ([`Matcher`]), the chips ([`chips`]), "Filters · N" (the number of
//! chips: every filter with a panel group has one chip per value, and
//! search text has none), and the facets ([`pass`]).
//!
//! [`Matcher::new`] and [`chips`] take a [`Filter`] apart field by field
//! with no `..`, so a field added to `Filter` without an entry here does not
//! compile.
//!
//! Each filter that is on is one bit of a photo's "fails" mask. A photo
//! passes when the mask is empty. The facets come from the same mask in the
//! same pass: a photo that fails nothing counts toward the matching option
//! of every group, a photo that fails exactly one filter counts toward that
//! filter's group only, and a photo that fails two or more counts nowhere.

use std::cmp::Ordering;
use std::collections::HashSet;

use super::shape::{
    Chip, Facets, Filter, FolderFacet, FormatFacet, HiddenFilter, KindFilter, ShapeFilter,
    StarFilter, TagFilter, TagKind, TitleFilter,
};
use crate::album::{Album, sqlite_error};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::index::{IndexView, Kind, Photo, parse_date};
use crate::media::FORMATS;
use crate::scan::order::natural_cmp;
use crate::text;

const STAR: u16 = 1;
const SHAPE: u16 = 1 << 1;
const HIDDEN: u16 = 1 << 2;
const DATES: u16 = 1 << 3;
const FOLDER: u16 = 1 << 4;
const LOCATION: u16 = 1 << 5;
const HAS_PEOPLE: u16 = 1 << 6;
/// People and tags: one bit, as neither has a facet.
const CONTENT: u16 = 1 << 7;
const LOW_QUALITY: u16 = 1 << 8;
const NEAR_DUPLICATES: u16 = 1 << 9;
/// Search text: no group, so a photo failing it counts in no facet.
const TEXT: u16 = 1 << 10;
/// The kinds of the media type filter.
const KIND: u16 = 1 << 11;
/// The formats of the media type filter.
const FORMAT: u16 = 1 << 12;

/// The media type filter's kind of `p` (owner's feedback, #165).
pub(super) fn kind_of(p: &Photo) -> KindFilter {
    match p.kind {
        Kind::Raw => KindFilter::Raw,
        Kind::Video => KindFilter::Video,
        Kind::Image if p.animated() => KindFilter::Animated,
        Kind::Image => KindFilter::Still,
    }
}

/// The photo ids of the people and tags of a filter: those with every
/// listed person and every listed tag. None when neither is on.
pub(super) type Content = Option<HashSet<u32>>;

/// Refuses a filter value that is not allowed: a date that is not a real
/// calendar day `YYYY-MM-DD`, or a blank person or tag.
pub(super) fn validate(filter: &Filter) -> AppResult<()> {
    let bad = |what: &str| {
        Err(AppError::new(
            ErrorCode::BadQuery,
            text::query::bad_value(what),
        ))
    };
    for day in [&filter.from, &filter.to].into_iter().flatten() {
        if day_of(day).is_none() {
            return bad(day);
        }
    }
    for person in filter.people.iter().flatten() {
        if person.trim().is_empty() {
            return bad(person);
        }
    }
    for tag in filter.tags.iter().flatten() {
        if tag.value.trim().is_empty() {
            return bad(&tag.value);
        }
    }
    Ok(())
}

/// A `YYYY-MM-DD` day as days from 1970-01-01; None when it is not a real
/// calendar day.
pub(super) fn day_of(day: &str) -> Option<i64> {
    if day.len() != 10 {
        return None;
    }
    parse_date(&format!("{day}T00:00:00")).map(|s| s.div_euclid(86_400))
}

/// Looks up the photo ids of the filter's people and tags (docs/05-organising.md,
/// "How Rust runs a query", step 2). People match ignoring case (the
/// `people.name` column is `NOCASE`); a tag's value is trimmed and
/// lower-cased and must equal a whole label.
pub(super) fn content(album: &Album, filter: &Filter) -> AppResult<Content> {
    let people = filter.people.as_deref().unwrap_or_default();
    let tags = filter.tags.as_deref().unwrap_or_default();
    if people.is_empty() && tags.is_empty() && filter.title.is_none() {
        return Ok(None);
    }
    album.db().read(|conn| {
        let failed = sqlite_error(text::query::READING_ROWS);
        let mut all: Option<HashSet<u32>> = None;
        let mut keep = |ids: HashSet<u32>| {
            all = Some(match all.take() {
                None => ids,
                Some(had) => had.intersection(&ids).copied().collect(),
            });
        };
        if let Some(title) = filter.title {
            // An album from before fields (read view-only) has no titles.
            let known = conn
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .map_err(&failed)?
                >= 7;
            let sql = match (known, title) {
                (true, TitleFilter::Yes) => "SELECT id FROM photos WHERE title IS NOT NULL",
                (true, TitleFilter::No) => "SELECT id FROM photos WHERE title IS NULL",
                (false, TitleFilter::Yes) => "SELECT id FROM photos WHERE 0",
                (false, TitleFilter::No) => "SELECT id FROM photos",
            };
            keep(ids(&mut conn.prepare_cached(sql).map_err(&failed)?, ()).map_err(&failed)?);
        }
        let mut person = conn
            .prepare_cached(
                "SELECT pp.photo_id FROM photo_people pp JOIN people pe ON pe.id = pp.person_id
                  WHERE pe.name = ?1",
            )
            .map_err(&failed)?;
        for name in people {
            keep(ids(&mut person, (name.trim(),)).map_err(&failed)?);
        }
        let mut label = conn
            .prepare_cached("SELECT photo_id FROM photo_labels WHERE kind = ?1 AND label = ?2")
            .map_err(&failed)?;
        for TagFilter {
            kind,
            value,
            tagger,
            at_least,
        } in tags
        {
            let value = value.trim().to_lowercase();
            if let Some(tagger) = tagger {
                // A photo info field stands where a tagger would (issue 311).
                keep(
                    match tagger.id.strip_prefix(FIELD) {
                        Some(field) => field_ids(conn, field, &value),
                        None => tagger_ids(conn, &tagger.id, &value),
                    }
                    .map_err(&failed)?,
                );
                continue;
            }
            if let (TagKind::Object, Some(n)) = (kind, at_least) {
                keep(counted_ids(conn, &value, *n).map_err(&failed)?);
                continue;
            }
            let kind = match kind {
                TagKind::Keyword => "keyword",
                TagKind::Object => "object",
            };
            keep(ids(&mut label, (kind, value)).map_err(&failed)?);
        }
        Ok(all)
    })
}

/// The photos in which one tagger counted at least `n` of the object
/// `label` (lower case; issue 330).
fn counted_ids(conn: &rusqlite::Connection, label: &str, n: u32) -> rusqlite::Result<HashSet<u32>> {
    // Before version 9 (an older album read view-only) labels had no count;
    // the taggers' rows do.
    let old = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 9;
    ids(
        &mut conn.prepare_cached(if old {
            "SELECT DISTINCT t.photo_id FROM tags t,
                    json_each(CASE WHEN json_valid(t.objects) THEN t.objects ELSE '[]' END) j
              WHERE t.status = 'done' AND lower(json_extract(j.value, '$.label')) = ?1
                AND json_extract(j.value, '$.count') >= ?2"
        } else {
            "SELECT DISTINCT photo_id FROM photo_labels
              WHERE kind = 'object' AND label = ?1 AND count >= ?2"
        })?,
        (label, n),
    )
}

/// The photos one tagger gave `value` (lower case): one of its labels in
/// `photo_labels`, of any kind, or the same words, in order, in the
/// description of one of its done rows (issue 285).
fn tagger_ids(
    conn: &rusqlite::Connection,
    tagger: &str,
    value: &str,
) -> rusqlite::Result<HashSet<u32>> {
    // Before version 4 (an older album read view-only) labels kept no
    // tagger and a row's tagger was its part: only descriptions match.
    let old = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 4;
    let mut found = if old {
        HashSet::new()
    } else {
        ids(
            &mut conn.prepare_cached(
                "SELECT DISTINCT photo_id FROM photo_labels WHERE tagger = ?1 AND label = ?2",
            )?,
            (tagger, value),
        )?
    };
    let want = text_words(value);
    if want.is_empty() {
        return Ok(found);
    }
    let mut st = conn.prepare_cached(if old {
        "SELECT photo_id, description FROM tags
          WHERE part = ?1 AND status = 'done' AND description LIKE ?2"
    } else {
        "SELECT photo_id, description FROM tags
          WHERE tagger = ?1 AND status = 'done' AND description LIKE ?2"
    })?;
    // A word holds only letters and digits, so it needs no LIKE escapes.
    // LIKE folds the case of ASCII letters only, so a word with others is
    // checked in Rust alone.
    let like = if want[0].is_ascii() {
        format!("%{}%", want[0])
    } else {
        "%".to_owned()
    };
    let rows = st.query_map((tagger, like), |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (id, description) = row?;
        let lower = description.to_lowercase();
        let words = text_words(&lower);
        if words.windows(want.len()).any(|w| w == want.as_slice())
            && let Ok(id) = u32::try_from(id)
        {
            found.insert(id);
        }
    }
    Ok(found)
}

/// The prefix of the id a `<field name>:value` word gives its filter: the
/// field's id follows (docs/05-organising.md, "A field's name").
pub const FIELD: &str = "field:";

/// The photos whose value of photo info field `field` holds the words of
/// `value` (lower case), in order (issue 311).
fn field_ids(
    conn: &rusqlite::Connection,
    field: &str,
    value: &str,
) -> rusqlite::Result<HashSet<u32>> {
    use crate::info::fields::{NOTES, PLACE_NAME, TITLE};
    let mut found = HashSet::new();
    let want = text_words(value);
    // An album from before fields (read view-only) has no such values.
    if want.is_empty() || conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 7
    {
        return Ok(found);
    }
    let mut st = conn.prepare_cached(match field {
        TITLE => "SELECT id, title FROM photos WHERE ?1 = ?1 AND title LIKE ?2",
        NOTES => "SELECT id, notes FROM photos WHERE ?1 = ?1 AND notes LIKE ?2",
        PLACE_NAME => "SELECT id, loc_name FROM photos WHERE ?1 = ?1 AND loc_name LIKE ?2",
        _ => "SELECT photo_id, value FROM field_values WHERE field_id = ?1 AND value LIKE ?2",
    })?;
    let like = if want[0].is_ascii() {
        format!("%{}%", want[0])
    } else {
        "%".to_owned()
    };
    let rows = st.query_map((field, like), |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (id, text) = row?;
        let lower = text.to_lowercase();
        let words = text_words(&lower);
        if words.windows(want.len()).any(|w| w == want.as_slice())
            && let Ok(id) = u32::try_from(id)
        {
            found.insert(id);
        }
    }
    Ok(found)
}

/// The words of a text: runs of letters and digits.
fn text_words(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

fn ids(
    stmt: &mut rusqlite::CachedStatement<'_>,
    params: impl rusqlite::Params,
) -> rusqlite::Result<HashSet<u32>> {
    stmt.query_map(params, |r| r.get::<_, i64>(0))?
        .map(|id| id.map(|id| u32::try_from(id).ok()))
        .filter_map(Result::transpose)
        .collect()
}

/// Which folder the folder filter asks for.
#[derive(Clone, Copy)]
enum FolderWant {
    Any,
    /// A folder of the index.
    Is(u32),
    /// A folder no photo is in: nothing matches.
    Nowhere,
}

/// Decides which filters a photo fails.
pub(super) struct Matcher<'a> {
    star: Option<StarFilter>,
    shape: Option<ShapeFilter>,
    hidden: Option<HiddenFilter>,
    /// The first and last day, inclusive, as days from 1970-01-01.
    days: Option<(i64, i64)>,
    folder: FolderWant,
    has_location: bool,
    has_people: bool,
    content: Option<&'a HashSet<u32>>,
    /// The photos the search text matches; None when there is no search
    /// text.
    text: Option<&'a HashSet<u32>>,
    low_quality: bool,
    near_duplicates: bool,
    /// The kinds shown; None shows every kind.
    kinds: Option<Vec<KindFilter>>,
    /// Per registry format, whether it is shown; None shows every format.
    formats: Option<Vec<bool>>,
}

impl<'a> Matcher<'a> {
    /// The matcher for a [`validate`]d, normalised `filter` over `view`,
    /// with the ids of its people and tags and of its search text.
    pub(super) fn new(
        view: &IndexView<'_>,
        filter: &Filter,
        content: &'a Content,
        text: &'a Option<HashSet<u32>>,
    ) -> Self {
        let Filter {
            star,
            shape,
            hidden,
            from,
            to,
            folder,
            has_location,
            has_people,
            title: _,
            people: _,
            tags: _,
            low_quality,
            near_duplicates,
            kinds,
            formats,
        } = filter;
        let formats = formats.as_ref().map(|want| {
            FORMATS
                .iter()
                .map(|f| want.iter().any(|w| w == f.id))
                .collect()
        });
        let from_day = from.as_deref().and_then(day_of);
        let to_day = to.as_deref().and_then(day_of);
        let days = (from_day.is_some() || to_day.is_some())
            .then(|| (from_day.unwrap_or(i64::MIN), to_day.unwrap_or(i64::MAX)));
        let folder = match folder {
            None => FolderWant::Any,
            Some(want) => (0..view.folder_count())
                .filter_map(|i| u32::try_from(i).ok())
                .find(|&i| view.folder(i) == want)
                .map_or(FolderWant::Nowhere, FolderWant::Is),
        };
        Self {
            star: *star,
            shape: *shape,
            hidden: *hidden,
            days,
            folder,
            has_location: has_location.unwrap_or(false),
            has_people: has_people.unwrap_or(false),
            content: content.as_ref(),
            text: text.as_ref(),
            low_quality: low_quality.unwrap_or(false),
            near_duplicates: near_duplicates.unwrap_or(false),
            kinds: kinds.clone(),
            formats,
        }
    }

    /// Whether `p` passes every filter but the search text: the test a
    /// photo found by meaning must pass (docs/05-organising.md, "How it
    /// combines").
    pub(super) fn passes_but_text(&self, p: &Photo) -> bool {
        self.fails(p) & !TEXT == 0
    }

    /// The filters `p` fails, one bit each.
    fn fails(&self, p: &Photo) -> u16 {
        let mut fails = 0;
        let mut fail = |bit: u16, passes: bool| {
            if !passes {
                fails |= bit;
            }
        };
        if let Some(star) = self.star {
            fail(STAR, p.star() == (star == StarFilter::Yes));
        }
        if let Some(shape) = self.shape {
            fail(SHAPE, shape_of(p) == Some(shape));
        }
        match self.hidden {
            None => fail(HIDDEN, !p.hidden()),
            Some(HiddenFilter::Show) => {}
            Some(HiddenFilter::Only) => fail(HIDDEN, p.hidden()),
        }
        if let Some((from, to)) = self.days {
            fail(
                DATES,
                p.date()
                    .map(|d| d.div_euclid(86_400))
                    .is_some_and(|day| from <= day && day <= to),
            );
        }
        match self.folder {
            FolderWant::Any => {}
            FolderWant::Is(f) => fail(FOLDER, p.folder == f),
            FolderWant::Nowhere => fail(FOLDER, false),
        }
        if self.has_location {
            fail(LOCATION, p.has_location());
        }
        if self.has_people {
            fail(HAS_PEOPLE, p.people > 0);
        }
        if let Some(ids) = self.content {
            fail(CONTENT, ids.contains(&p.id));
        }
        if let Some(ids) = self.text {
            fail(TEXT, ids.contains(&p.id));
        }
        if self.low_quality {
            fail(LOW_QUALITY, p.derived.quality_flags != 0);
        }
        if self.near_duplicates {
            fail(NEAR_DUPLICATES, p.derived.burst.is_some());
        }
        if let Some(kinds) = &self.kinds {
            fail(KIND, kinds.contains(&kind_of(p)));
        }
        if let Some(formats) = &self.formats {
            fail(
                FORMAT,
                formats.get(p.format as usize).copied().unwrap_or(false),
            );
        }
        fails
    }
}

/// Portrait when taller than wide, landscape when wider than tall; None
/// for a square photo or unknown dimensions.
fn shape_of(p: &Photo) -> Option<ShapeFilter> {
    if p.width == 0 || p.height == 0 {
        return None;
    }
    match p.height.cmp(&p.width) {
        Ordering::Greater => Some(ShapeFilter::Portrait),
        Ordering::Less => Some(ShapeFilter::Landscape),
        Ordering::Equal => None,
    }
}

/// What one pass over the album index gives.
pub(super) struct Passed<'v> {
    /// The photos that pass, in id order.
    pub shown: Vec<&'v Photo>,
    /// Y: every photo in the scope, hidden ones only when the Hidden
    /// filter is `show` or `only`.
    pub total: usize,
    /// The facets, when asked for.
    pub facets: Option<Facets>,
}

/// Runs `matcher` over every photo of `view`, counting the facets in the
/// same pass when `want_facets`.
pub(super) fn pass<'v>(
    view: &'v IndexView<'_>,
    matcher: &Matcher<'_>,
    want_facets: bool,
) -> Passed<'v> {
    let photos = view.photos();
    let mut shown = Vec::with_capacity(photos.len());
    let mut total = 0;
    let mut f = Facets::default();
    let mut folders = if want_facets {
        vec![None::<u32>; view.folder_count()]
    } else {
        Vec::new()
    };
    // Per registry format: None while no photo in the scope has it.
    let mut formats = if want_facets {
        vec![None::<u32>; FORMATS.len()]
    } else {
        Vec::new()
    };
    for p in photos {
        if matcher.hidden.is_some() || !p.hidden() {
            total += 1;
        }
        let fails = matcher.fails(p);
        if fails == 0 {
            shown.push(p);
        }
        if !want_facets {
            continue;
        }
        if let Some(n) = folders.get_mut(p.folder as usize) {
            // Listed whatever it counts: the folder holds a photo.
            let n = n.get_or_insert(0);
            if fails & !FOLDER == 0 {
                *n += 1;
            }
        }
        // `counts(bit)`: the photo counts toward the group of `bit`.
        let counts = |bit: u16| fails & !bit == 0;
        if counts(STAR) {
            if p.star() {
                f.star.yes += 1;
            } else {
                f.star.no += 1;
            }
        }
        if counts(SHAPE) {
            match shape_of(p) {
                Some(ShapeFilter::Portrait) => f.shape.portrait += 1,
                Some(ShapeFilter::Landscape) => f.shape.landscape += 1,
                None => {}
            }
        }
        if counts(HIDDEN) && p.hidden() {
            f.hidden += 1;
        }
        if counts(LOCATION) && p.has_location() {
            f.has_location += 1;
        }
        if counts(HAS_PEOPLE) && p.people > 0 {
            f.has_people += 1;
        }
        if counts(LOW_QUALITY) && p.derived.quality_flags != 0 {
            f.low_quality += 1;
        }
        if counts(NEAR_DUPLICATES) && p.derived.burst.is_some() {
            f.near_duplicates += 1;
        }
        if counts(KIND) {
            match kind_of(p) {
                KindFilter::Still => f.kinds.still += 1,
                KindFilter::Animated => f.kinds.animated += 1,
                KindFilter::Raw => f.kinds.raw += 1,
                KindFilter::Video => f.kinds.video += 1,
            }
        }
        if let Some(n) = formats.get_mut(p.format as usize) {
            // Listed whatever it counts: a photo in the scope has it.
            let n = n.get_or_insert(0);
            if counts(FORMAT) {
                *n += 1;
            }
        }
    }
    let facets = want_facets.then(|| {
        f.folders = folder_facets(view, &folders);
        f.formats = FORMATS
            .iter()
            .zip(&formats)
            .filter_map(|(format, n)| {
                Some(FormatFacet {
                    format: format.id.to_owned(),
                    label: format.label.to_owned(),
                    count: (*n)?,
                })
            })
            .collect();
        f
    });
    Passed {
        shown,
        total,
        facets,
    }
}

/// The folder list: the folders that hold a photo, the top folder first
/// and the rest in the natural order.
fn folder_facets(view: &IndexView<'_>, counts: &[Option<u32>]) -> Vec<FolderFacet> {
    let top = view.scope();
    let mut list: Vec<FolderFacet> = counts
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            let count = (*n)?;
            let folder = view.folder(u32::try_from(i).ok()?).to_owned();
            Some(FolderFacet {
                label: folder_label(&folder, top),
                folder,
                count,
            })
        })
        .collect();
    list.sort_by(|a, b| {
        (a.folder != top)
            .cmp(&(b.folder != top))
            .then_with(|| natural_cmp(&a.folder, &b.folder))
    });
    list
}

/// "Top folder" for the scope's own folder, else the path.
fn folder_label(folder: &str, top: &str) -> String {
    if folder == top {
        text::query::TOP_FOLDER.to_owned()
    } else {
        folder.to_owned()
    }
}

/// The search text's chip, "Photos with 'lake'". Removing it clears the
/// search text and keeps every filter, so its `remove` is the filter as it
/// is; the page knows it by its id, `search`.
pub(super) fn search_chip(filter: &Filter, search: &str) -> Chip {
    Chip {
        id: SEARCH_CHIP.to_owned(),
        text: text::query::chip::search(search.trim()),
        remove: filter.clone(),
    }
}

/// The id of the search text's chip.
pub const SEARCH_CHIP: &str = "search";

/// One chip per filter that is on, in the order of the list of filters.
/// `filter` is normalised; `top` is the scope's folder.
pub(super) fn chips(filter: &Filter, top: &str) -> Vec<Chip> {
    let Filter {
        star,
        shape,
        hidden,
        from,
        to,
        folder,
        has_location,
        has_people,
        title,
        people,
        tags,
        low_quality,
        near_duplicates,
        kinds,
        formats,
    } = filter;
    use text::query::chip as t;
    let mut chips = Vec::new();
    let mut chip = |id: String, text: String, remove: &dyn Fn(&mut Filter)| {
        let mut without = filter.clone();
        remove(&mut without);
        chips.push(Chip {
            id,
            text,
            remove: without.normalised(),
        });
    };
    if let Some(star) = star {
        let text = match star {
            StarFilter::Yes => t::STARRED,
            StarFilter::No => t::NOT_STARRED,
        };
        chip("star".into(), text.into(), &|f| f.star = None);
    }
    if let Some(shape) = shape {
        let text = match shape {
            ShapeFilter::Portrait => t::PORTRAIT,
            ShapeFilter::Landscape => t::LANDSCAPE,
        };
        chip("shape".into(), text.into(), &|f| f.shape = None);
    }
    if let Some(hidden) = hidden {
        let text = match hidden {
            HiddenFilter::Show => t::HIDDEN_SHOWN,
            HiddenFilter::Only => t::ONLY_HIDDEN,
        };
        chip("hidden".into(), text.into(), &|f| f.hidden = None);
    }
    if from.is_some() || to.is_some() {
        chip(
            "dates".into(),
            t::dates(from.as_deref(), to.as_deref()),
            &|f| {
                f.from = None;
                f.to = None;
            },
        );
    }
    if let Some(folder) = folder {
        chip("folder".into(), folder_label(folder, top), &|f| {
            f.folder = None
        });
    }
    if has_location.is_some() {
        chip("has_location".into(), t::HAS_LOCATION.into(), &|f| {
            f.has_location = None
        });
    }
    if has_people.is_some() {
        chip("has_people".into(), t::HAS_PEOPLE.into(), &|f| {
            f.has_people = None
        });
    }
    if let Some(title) = title {
        let text = match title {
            TitleFilter::Yes => t::HAS_TITLE,
            TitleFilter::No => t::NO_TITLE,
        };
        chip("title".into(), text.into(), &|f| f.title = None);
    }
    for (i, name) in people.iter().flatten().enumerate() {
        chip(format!("person:{name}"), name.clone(), &|f| {
            if let Some(p) = f.people.as_mut() {
                p.remove(i);
            }
        });
    }
    for (i, tag) in tags.iter().flatten().enumerate() {
        let kind = match tag.kind {
            TagKind::Keyword => "keyword",
            TagKind::Object => "object",
        };
        let (id, text) = match &tag.tagger {
            Some(t) => (
                format!("tag:tagger:{}:{}", t.id, tag.value),
                t::tagger(&t.name, &tag.value),
            ),
            None => match tag.at_least {
                Some(n) => (
                    format!("tag:{kind}:{}>={n}", tag.value),
                    t::at_least(&tag.value, n),
                ),
                None => (format!("tag:{kind}:{}", tag.value), tag.value.clone()),
            },
        };
        chip(id, text, &|f| {
            if let Some(t) = f.tags.as_mut() {
                t.remove(i);
            }
        });
    }
    if low_quality.is_some() {
        chip("low_quality".into(), t::LOW_QUALITY.into(), &|f| {
            f.low_quality = None
        });
    }
    if near_duplicates.is_some() {
        chip("near_duplicates".into(), t::NEAR_DUPLICATES.into(), &|f| {
            f.near_duplicates = None;
        });
    }
    if let Some(kinds) = kinds {
        chip("kinds".into(), t::kinds(kinds), &|f| f.kinds = None);
    }
    for (i, id) in formats.iter().flatten().enumerate() {
        let label = crate::media::format_by_id(id).map_or(id.as_str(), |f| f.label);
        chip(format!("format:{id}"), label.to_owned(), &|f| {
            if let Some(list) = f.formats.as_mut() {
                list.remove(i);
            }
        });
    }
    chips
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::album::schema::{MIGRATIONS, NewAlbumMeta, migrate_with};

    #[test]
    fn a_tagger_tag_on_an_album_older_than_version_4_matches_descriptions_only() {
        // An older album read view-only is not migrated: its labels keep no
        // tagger and a row's tagger is its part.
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, &MIGRATIONS[..2], NewAlbumMeta::now).unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = OFF;
             INSERT INTO tags (photo_id, part, model_id, status, description, made_at)
               VALUES (1, 'describe', 'm', 'done', 'A dog by the lake.', 1);
             INSERT INTO photo_labels (kind, label, photo_id) VALUES ('object', 'dog', 2);",
        )
        .unwrap();
        let found = tagger_ids(&conn, "describe", "dog").unwrap();
        assert_eq!(found, HashSet::from([1]));
    }
}
