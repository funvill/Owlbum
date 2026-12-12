//! The query engine: runs queries over the album index and keeps their
//! results under tokens (docs/05-organising.md, "How Rust runs a query").

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::OptionalExtension;

use super::filter::{self, Content, Matcher};
use super::keep::settle_stacked;
use super::shape::{Facets, Filter, Keep, Located, Query, QueryResult, QuerySort, QueryView, Row};
use super::stack::{self, Stacks};
use super::tile_shapes::{TileShapes, encode, shape_of};
use super::{search, sort, support, timeline};
use crate::album::{Album, sqlite_error};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::index::Kind;
use crate::media::MediaKind;
use crate::scan::memory::Overlay;
use crate::tagging::meaning::MOST;
use crate::text;

/// How many results are kept. An older token answers `query_expired`.
pub const TOKENS_KEPT: usize = 4;

/// The most rows one `query_window` answers; a larger `limit` is taken as
/// this.
pub const WINDOW_MAX: u32 = 500;

/// Numbers every token in the process, so a token of one album (or of an
/// album opened earlier) never names another's result.
static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

/// One result kept under its token.
#[derive(Debug)]
struct Held {
    token: String,
    /// Photo ids, one per tile, in order.
    tiles: Vec<u32>,
    /// The stacks of the tiles, and the photos folded inside closed ones.
    /// Shared with the same result after a meaning segment is added.
    stacks: Arc<Stacks>,
    /// The normalised filter the result was made with, and its people and
    /// tag ids, for `query_facets`.
    filter: Filter,
    content: Content,
    /// The photos its search text matched; None without search text.
    text: Option<HashSet<u32>>,
    /// The search text as sent, and the view, for search by meaning.
    search: Option<String>,
    view: QueryView,
    /// How many tiles came from the query; any after them are its meaning
    /// segment.
    base: usize,
    /// X of "Showing X of Y" for the query alone: photos, stacks unfolded.
    photos: u32,
}

/// Runs queries for one open album and keeps the last [`TOKENS_KEPT`]
/// results. The shell holds one per open album, so tokens die with it.
#[derive(Debug, Default)]
pub struct QueryEngine {
    held: Mutex<VecDeque<Arc<Held>>>,
}

/// The display facts of a row that the album index does not keep.
struct Display {
    rel_path: String,
    file_name: String,
    thumb_key: String,
    kind: MediaKind,
    width: u32,
    height: u32,
    duration_ms: Option<u64>,
    star: bool,
    hidden: bool,
    /// `photos.edit` as stored.
    edit: Option<String>,
}

/// What a row takes from the album index.
#[derive(Clone, Copy)]
struct Indexed {
    width: u32,
    height: u32,
    kind: Kind,
    star: bool,
    hidden: bool,
    score: Option<i32>,
    located: bool,
}

impl QueryEngine {
    /// An engine holding no results.
    pub fn new() -> Self {
        Self::default()
    }

    /// `query_run`: works out the ordered tiles of `query`, keeps them
    /// under a new token, and settles `keep` against them.
    pub fn run(&self, album: &Album, query: &Query, keep: Option<&Keep>) -> AppResult<QueryResult> {
        self.run_with(album, &Overlay::default(), query, keep)
    }

    /// [`Self::run`] for an album that may hold rows in memory: those rows
    /// are not in the `search` table, so search text matches them on their
    /// file name.
    pub fn run_with(
        &self,
        album: &Album,
        overlay: &Overlay,
        query: &Query,
        keep: Option<&Keep>,
    ) -> AppResult<QueryResult> {
        support::check(query)?;
        let filter = query.filter.normalised();
        filter::validate(&filter)?;
        let content = filter::content(album, &filter)?;
        let text = search::matching(album, overlay, query.search.as_deref())?;
        // Read before the index: a change landing in between makes this
        // result newer than its revision says, never older, so the page's
        // "is the event newer" test can only re-run once too often.
        let revision = album.revision();
        // The old result is looked up before the new one is stored, which
        // may drop it.
        let old = keep.and_then(|k| self.find(&k.token));
        // The timeline is always in date order; the chosen sort is kept for
        // the other views.
        let is_timeline = query.view == QueryView::Timeline;
        let order = if is_timeline {
            QuerySort::Date
        } else {
            query.sort
        };
        let reversed = query.reversed && !is_timeline;
        // The map gives every photo its own marker, so it never folds.
        let folding = query.stack && query.view != QueryView::Map;
        let (tiles, stacks, photos, album_photos, total, facets, chips, grouped) =
            album.index().read(|v| {
                let matcher = Matcher::new(v, &filter, &content, &text);
                let passed = filter::pass(v, &matcher, query.want_facets);
                let sorted = sort::order(v, &passed.shown, order, reversed);
                let photos = sorted.len();
                let (tiles, stacks) = if folding {
                    stack::fold(&passed.shown, sorted, &query.open_stacks)
                } else {
                    (sorted, Stacks::default())
                };
                let grouped = is_timeline.then(|| {
                    timeline::groups(v, &tiles, query.timeline_unit, |i| stacks.weight(i))
                });
                (
                    tiles,
                    stacks,
                    photos,
                    v.len(),
                    passed.total,
                    passed.facets,
                    filter::chips(&filter, v.scope()),
                    grouped,
                )
            });
        let (groups, unit) = grouped.map_or((None, None), |(g, u)| (Some(g), Some(u)));
        // The panel's filters are counted on the Filters button; the search
        // text's chip leads the row but is not one of them (owner's
        // feedback, issue 196).
        let panel_count = self::count(chips.len());
        let mut chips = chips;
        if let Some(search) = query.search.as_deref()
            && support::is_search(Some(search))
        {
            chips.insert(0, filter::search_chip(&filter, search));
        }
        // Every photo that passes, stacks unfolded.
        let photos = count(photos);
        let kept = keep.map(|k| {
            settle_stacked(
                k,
                old.as_deref().map(|h| (h.tiles.as_slice(), &*h.stacks)),
                (&tiles, &stacks),
            )
        });
        let count = count(tiles.len());
        let token = format!("q{}", NEXT_TOKEN.fetch_add(1, Ordering::Relaxed));
        self.store(Held {
            token: token.clone(),
            base: tiles.len(),
            tiles,
            stacks: Arc::new(stacks),
            filter,
            content,
            text,
            search: query.search.clone(),
            view: query.view,
            photos,
        });
        Ok(QueryResult {
            token,
            revision,
            count,
            photos,
            total: self::count(total),
            album_photos: self::count(album_photos),
            filtered: !query.filter.is_empty() || support::is_search(query.search.as_deref()),
            panel_count,
            chips,
            groups,
            unit,
            kept,
            facets,
        })
    }

    /// `query_facets`: the counts beside the filter panel's options for the
    /// query `token` was made from, over the album index as it is now.
    pub fn facets(&self, album: &Album, token: &str) -> AppResult<Facets> {
        let held = self.held(token)?;
        Ok(album.index().read(|v| {
            let matcher = Matcher::new(v, &held.filter, &held.content, &held.text);
            filter::pass(v, &matcher, true).facets.unwrap_or_default()
        }))
    }

    /// `query_window`: the rows at `offset`, at most `limit` and at most
    /// [`WINDOW_MAX`]. Fewer only at the end of the result.
    ///
    /// The rows are read as they are now. A row whose photo left the
    /// database since the run (Tidy) keeps its place as a stand-in with
    /// empty texts, so the window's length never changes under the page;
    /// the page re-runs on the `album_changed` that follows.
    pub fn window(
        &self,
        album: &Album,
        overlay: &Overlay,
        token: &str,
        offset: u32,
        limit: u32,
    ) -> AppResult<Vec<Row>> {
        let held = self.held(token)?;
        let start = (offset as usize).min(held.tiles.len());
        let end = start
            .saturating_add(limit.min(WINDOW_MAX) as usize)
            .min(held.tiles.len());
        let ids = &held.tiles[start..end];
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        // A row held in memory (a view-only album) replaces the
        // database's row with the same id.
        let mut display: Vec<Option<Display>> = ids
            .iter()
            .map(|&id| {
                overlay
                    .get(i64::from(id))
                    .filter(|r| !r.missing)
                    .map(|r| Display {
                        rel_path: r.rel_path.clone(),
                        file_name: r.file_name().to_owned(),
                        thumb_key: r.facts.thumb_key.clone(),
                        kind: r.facts.kind,
                        width: r.facts.width,
                        height: r.facts.height,
                        duration_ms: r.facts.duration_ms,
                        star: false,
                        hidden: false,
                        edit: None,
                    })
            })
            .collect();
        let indexed: Vec<Option<Indexed>> = album.index().read(|v| {
            ids.iter()
                .map(|&id| {
                    v.get(id).map(|p| Indexed {
                        width: p.width,
                        height: p.height,
                        kind: p.kind,
                        star: p.star(),
                        hidden: p.hidden(),
                        score: p.derived.score,
                        located: p.has_location(),
                    })
                })
                .collect()
        });
        album.db().read(|conn| {
            let failed = sqlite_error(text::query::READING_ROWS);
            // One read transaction for the whole window. Without it each
            // lookup is its own transaction, which takes and drops the
            // file's shared lock: 200 rows took 20 to 30 ms at 100,000
            // photos on Windows, against 0.4 ms in one (#26).
            let tx = conn.unchecked_transaction().map_err(&failed)?;
            let mut stmt = tx
                .prepare_cached(concat!(
                    "SELECT rel_path, file_name, thumb_key, kind, width, height, duration_ms, star, hidden, ",
                    crate::edit::save::drawn_edit!(),
                    " FROM photos WHERE id = ?1",
                ))
                .map_err(&failed)?;
            for (slot, &id) in display.iter_mut().zip(ids) {
                if slot.is_some() {
                    continue;
                }
                *slot = stmt
                    .query_row([i64::from(id)], |r| {
                        Ok(Display {
                            rel_path: r.get(0)?,
                            file_name: r.get(1)?,
                            thumb_key: r.get(2)?,
                            kind: media_kind(&r.get::<_, String>(3)?),
                            width: u32::try_from(r.get::<_, i64>(4)?).unwrap_or(0),
                            height: u32::try_from(r.get::<_, i64>(5)?).unwrap_or(0),
                            duration_ms: r
                                .get::<_, Option<i64>>(6)?
                                .and_then(|d| u64::try_from(d).ok()),
                            star: r.get::<_, i64>(7)? != 0,
                            hidden: r.get::<_, i64>(8)? != 0,
                            edit: r.get(9)?,
                        })
                    })
                    .optional()
                    .map_err(&failed)?;
            }
            drop(stmt);
            tx.commit().map_err(&failed)?;
            Ok(())
        })?;

        Ok(ids
            .iter()
            .zip(display)
            .zip(indexed)
            .enumerate()
            .map(|(i, ((&id, display), indexed))| {
                let mut row = row(id, display, indexed);
                row.stack = held.stacks.row(start + i, id);
                row
            })
            .collect())
    }

    /// `query_ids`: the ids of the tiles at `offset`, at most `limit`, in
    /// order: the face of a closed stack, never its folded members. There is no cap: Ctrl+A asks for the whole result at once.
    /// Fewer only at the end of the result.
    pub fn ids(&self, token: &str, offset: u32, limit: u32) -> AppResult<Vec<i64>> {
        let held = self.held(token)?;
        let start = (offset as usize).min(held.tiles.len());
        let end = start.saturating_add(limit as usize).min(held.tiles.len());
        Ok(held.tiles[start..end]
            .iter()
            .map(|&id| i64::from(id))
            .collect())
    }

    /// `query_shapes`: the shape of every tile of a result, in order: a
    /// closed stack's face for the stack. The album index's size is used,
    /// as in [`Self::window`]; a row held in memory (a view-only album)
    /// gives its own; 1 when neither knows it.
    pub fn shapes(&self, album: &Album, overlay: &Overlay, token: &str) -> AppResult<TileShapes> {
        let held = self.held(token)?;
        let shapes: Vec<f64> = album.index().read(|v| {
            held.tiles
                .iter()
                .map(|&id| {
                    v.get(id)
                        .map(|p| (p.width, p.height))
                        .or_else(|| {
                            overlay
                                .get(i64::from(id))
                                .map(|r| (r.facts.width, r.facts.height))
                        })
                        .map_or(1.0, |(w, h)| shape_of(w, h))
                })
                .collect()
        });
        Ok(encode(shapes))
    }

    /// `query_locate`: where photo `id` sits in a result; None when it is
    /// not in it.
    pub fn locate(&self, token: &str, id: i64) -> AppResult<Option<Located>> {
        let held = self.held(token)?;
        let Ok(tile) = u32::try_from(id) else {
            return Ok(None);
        };
        if let Some(i) = held.tiles.iter().position(|&t| t == tile) {
            return Ok(Some(Located::At { index: count(i) }));
        }
        Ok(held
            .stacks
            .folded_in(tile)
            .map(|stack| Located::Folded { folded_in: stack }))
    }

    /// The free text `search_meaning` searches for the result `token`
    /// names: its search text, trimmed. None for a result of the timeline
    /// or the map, which take no meaning segment, and without search text.
    /// `query_expired` for a token that was dropped.
    pub fn meaning_text(&self, token: &str) -> AppResult<Option<String>> {
        let held = self.held(token)?;
        Ok(held
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| held.view == QueryView::Grid && !s.is_empty())
            .map(str::to_owned))
    }

    /// `search_meaning`'s last step (docs/07-tagging.md, "Algorithm"):
    /// appends `hits` (photo ids, best first) to the list held under
    /// `token` as its meaning segment, replacing any segment added before.
    /// A hit is dropped when it is not in the album index (missing, outside
    /// the scope), is a text match, fails another filter, or is a copy of a
    /// photo in the result or of an earlier hit; at most
    /// [`MOST`](crate::tagging::meaning::MOST) are kept. Answers the new
    /// count, the new X and where the segment starts (None when empty).
    pub fn append_meaning(
        &self,
        album: &Album,
        token: &str,
        hits: &[u32],
    ) -> AppResult<(u32, u32, Option<u32>)> {
        let held = self.held(token)?;
        let none = HashSet::new();
        let matched = held.text.as_ref().unwrap_or(&none);
        let (candidates, shown_text) = album.index().read(|v| {
            let matcher = Matcher::new(v, &held.filter, &held.content, &held.text);
            let passes = |id: u32| v.get(id).is_some_and(|p| matcher.passes_but_text(p));
            let candidates: Vec<u32> = hits
                .iter()
                .copied()
                .filter(|id| !matched.contains(id) && passes(*id))
                .collect();
            let shown: HashSet<u32> = if candidates.is_empty() {
                HashSet::new()
            } else {
                matched.iter().copied().filter(|&id| passes(id)).collect()
            };
            (candidates, shown)
        });
        let kept = if candidates.is_empty() {
            Vec::new()
        } else {
            album
                .db()
                .read(|conn| unique_pictures(conn, &candidates, &shown_text))?
        };
        let base = held.base;
        let start = (!kept.is_empty()).then(|| count(base));
        let added = kept.len();
        let mut tiles = Vec::with_capacity(base + added);
        tiles.extend_from_slice(&held.tiles[..base]);
        tiles.extend(kept);
        let photos = held.photos.saturating_add(count(added));
        let total = count(tiles.len());
        let new = Held {
            token: held.token.clone(),
            tiles,
            stacks: Arc::clone(&held.stacks),
            filter: held.filter.clone(),
            content: held.content.clone(),
            text: held.text.clone(),
            search: held.search.clone(),
            view: held.view,
            base,
            photos: held.photos,
        };
        let mut all = self.lock();
        let Some(slot) = all.iter_mut().find(|h| h.token == token) else {
            return Err(AppError::new(ErrorCode::QueryExpired, text::query::EXPIRED));
        };
        *slot = Arc::new(new);
        Ok((total, photos, start))
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<Arc<Held>>> {
        self.held.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn find(&self, token: &str) -> Option<Arc<Held>> {
        self.lock().iter().find(|h| h.token == token).cloned()
    }

    fn held(&self, token: &str) -> AppResult<Arc<Held>> {
        self.find(token)
            .ok_or_else(|| AppError::new(ErrorCode::QueryExpired, text::query::EXPIRED))
    }

    fn store(&self, held: Held) {
        let mut all = self.lock();
        all.push_back(Arc::new(held));
        while all.len() > TOKENS_KEPT {
            all.pop_front();
        }
    }
}

/// The first [`MOST`] of `candidates` (in order) that are not a copy of a
/// photo in `shown` or of an earlier candidate (docs/07-tagging.md,
/// "Copies of the same picture": the same `file_key` and `dHash`). A photo
/// with no `dHash` is a picture of its own.
fn unique_pictures(
    conn: &rusqlite::Connection,
    candidates: &[u32],
    shown: &HashSet<u32>,
) -> AppResult<Vec<u32>> {
    let failed = sqlite_error(text::query::READING_ROWS);
    let mut key = conn
        .prepare_cached(
            "SELECT file_key, json_extract(analysis, '$.dhash') FROM photos WHERE id = ?1",
        )
        .map_err(&failed)?;
    let mut twins = conn
        .prepare_cached(
            "SELECT id FROM photos
              WHERE file_key = ?1 AND json_extract(analysis, '$.dhash') = ?2 AND id != ?3",
        )
        .map_err(&failed)?;
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for &id in candidates {
        if kept.len() == MOST {
            break;
        }
        let picture: Option<(String, Option<String>)> = key
            .query_row([i64::from(id)], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(&failed)?;
        if let Some((file_key, Some(dhash))) = picture {
            if !seen.insert((file_key.clone(), dhash.clone())) {
                continue;
            }
            let ids = twins
                .query_map(rusqlite::params![file_key, dhash, i64::from(id)], |r| {
                    r.get::<_, i64>(0)
                })
                .map_err(&failed)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(&failed)?;
            if ids
                .iter()
                .any(|&t| u32::try_from(t).is_ok_and(|t| shown.contains(&t)))
            {
                continue;
            }
        }
        kept.push(id);
    }
    Ok(kept)
}

/// Builds one row. The album index is preferred for what it holds, so a
/// row agrees with the result it came from.
fn row(id: u32, display: Option<Display>, indexed: Option<Indexed>) -> Row {
    let d = display.unwrap_or(Display {
        rel_path: String::new(),
        file_name: String::new(),
        thumb_key: String::new(),
        kind: MediaKind::Image,
        width: 0,
        height: 0,
        duration_ms: None,
        star: false,
        hidden: false,
        edit: None,
    });
    let (width, height) = indexed.map_or((d.width, d.height), |i| (i.width, i.height));
    Row {
        id: i64::from(id),
        rel_path: d.rel_path,
        file_name: d.file_name,
        thumb_key: d.thumb_key,
        aspect: shape_of(width, height),
        kind: indexed.map_or(d.kind, |i| match i.kind {
            Kind::Image => MediaKind::Image,
            Kind::Raw => MediaKind::Raw,
            Kind::Video => MediaKind::Video,
        }),
        duration_ms: d.duration_ms,
        star: indexed.map_or(d.star, |i| i.star),
        hidden: indexed.map_or(d.hidden, |i| i.hidden),
        score: indexed.and_then(|i| i.score),
        located: indexed.is_some_and(|i| i.located),
        stack: None,
        edit_plan: crate::edit::store::stored_plan(i64::from(id), width, height, d.edit.as_deref()),
    }
}

/// `photos.kind` as the page names it; anything unknown is an image, as in
/// the album index.
fn media_kind(kind: &str) -> MediaKind {
    match kind {
        "raw" => MediaKind::Raw,
        "video" => MediaKind::Video,
        _ => MediaKind::Image,
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
