//! The main colour as a keyword (owner's feedback on 0.2.0, issue 236;
//! docs/05-organising.md, "Colour keyword"): "if the image is mostly blue,
//! add blue to the keywords". It needs no tagging model.
//!
//! The word comes from the scan's `colour_grid` (3 × 3 cells, each the mean
//! colour of a ninth of the picture), so albums scanned before it get their
//! words without decoding anything again. Each cell is named from a small
//! palette; when at least [`MOST_CELLS`] of the nine share a name, that name
//! is the photo's colour keyword. A picture with no clear main colour has
//! none.

use rusqlite::{OptionalExtension, Transaction, params};

use crate::album::{Album, sqlite_error};
use crate::error::AppResult;
use crate::index::Analysis;
use crate::text;

/// Cells (of 9) that must share a name: two thirds of the picture.
pub const MOST_CELLS: usize = 6;

/// Every word this can give, so a test or a filter can tell them.
pub const WORDS: [&str; 11] = [
    "red", "orange", "yellow", "green", "blue", "purple", "pink", "brown", "black", "white", "grey",
];

/// Below this spread between the largest and smallest channel (0 to 1) a
/// colour reads as a grey.
const NEUTRAL_CHROMA: f64 = 0.1;

/// The name of one mean colour.
pub fn name_of([r, g, b]: [u8; 3]) -> &'static str {
    let (r, g, b) = (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let chroma = max - min;
    let lightness = (max + min) / 2.0;
    if lightness < 0.12 || (chroma < NEUTRAL_CHROMA && lightness < 0.2) {
        return "black";
    }
    if lightness > 0.92 || (chroma < NEUTRAL_CHROMA && lightness > 0.8) {
        return "white";
    }
    if chroma < NEUTRAL_CHROMA {
        return "grey";
    }
    let hue = if max == r {
        60.0 * ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / chroma + 2.0)
    } else {
        60.0 * ((r - g) / chroma + 4.0)
    };
    match hue {
        h if !(15.0..345.0).contains(&h) => {
            if lightness > 0.75 {
                "pink"
            } else {
                "red"
            }
        }
        h if h < 50.0 && lightness < 0.4 => "brown",
        h if h < 40.0 => "orange",
        h if h < 70.0 => "yellow",
        h if h < 165.0 => "green",
        // Cyan reads as blue: sky and sea.
        h if h < 260.0 => "blue",
        h if h < 290.0 => "purple",
        _ => "pink",
    }
}

/// The colour keyword of a `colour_grid`, or None when no name covers
/// [`MOST_CELLS`] cells.
pub fn word_of(grid: &[u8; 27]) -> Option<&'static str> {
    let names: Vec<&'static str> = grid
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&c| name_of(c))
        .collect();
    WORDS
        .iter()
        .copied()
        .find(|w| names.iter().filter(|n| *n == w).count() >= MOST_CELLS)
}

/// The colour keyword of a photo's `analysis` JSON.
pub fn word_of_analysis(json: Option<&str>) -> Option<&'static str> {
    let a = Analysis::parse(json?)?;
    word_of(a.colour_grid()?)
}

/// The colour keyword of photo `id`, read in `tx`.
pub fn word_in(tx: &rusqlite::Connection, id: i64) -> AppResult<Option<&'static str>> {
    let json: Option<String> = tx
        .query_row("SELECT analysis FROM photos WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()
        .map_err(sqlite_error(text::album::WRITING_DATABASE))?
        .flatten();
    Ok(word_of_analysis(json.as_deref()))
}

/// Adds photo `id`'s colour keyword to `photo_labels`. The caller has just
/// cleared the photo's labels and reindexes it afterwards.
pub fn label(tx: &Transaction<'_>, id: i64) -> AppResult<()> {
    if let Some(word) = word_in(tx, id)? {
        tx.execute(
            "INSERT OR IGNORE INTO photo_labels (kind, label, photo_id) VALUES ('keyword', ?1, ?2)",
            params![word, id],
        )
        .map_err(sqlite_error(text::album::WRITING_DATABASE))?;
    }
    Ok(())
}

/// Brings photo `id`'s colour keyword in line with its analysis, touching
/// no other label (the scan calls it when it writes facts or an analysis):
/// adds the current word, and takes away any other colour word that its
/// newest keywords from a model do not also hold. The caller reindexes.
pub fn refresh(tx: &Transaction<'_>, id: i64) -> AppResult<()> {
    let failed = sqlite_error(text::album::WRITING_DATABASE);
    let word = word_in(tx, id)?;
    for other in WORDS.iter().filter(|w| Some(**w) != word) {
        tx.execute(
            "DELETE FROM photo_labels WHERE kind = 'keyword' AND label = ?1 AND photo_id = ?2
               AND NOT EXISTS (SELECT 1 FROM tags WHERE photo_id = ?2 AND part = 'keywords'
                                 AND status = 'done' AND instr(keywords, '\"' || ?1 || '\"') > 0)",
            params![other, id],
        )
        .map_err(&failed)?;
    }
    label(tx, id)
}

/// The `meta` key set once an album's colour keywords were worked out from
/// the analyses it already held.
const DONE_KEY: &str = "colour_keywords";

/// Gives every analysed photo of an album scanned before colour keywords
/// its keyword, once (the scan calls it first). Answers how many photos got
/// one. A view-only album is left alone.
pub fn backfill(album: &Album) -> AppResult<usize> {
    if album.is_view_only() {
        return Ok(0);
    }
    album.db().write(|tx| {
        let failed = sqlite_error(text::album::WRITING_DATABASE);
        let done: Option<String> = tx
            .query_row("SELECT value FROM meta WHERE key = ?1", [DONE_KEY], |r| {
                r.get(0)
            })
            .optional()
            .map_err(&failed)?;
        if done.is_some() {
            return Ok(0);
        }
        let rows: Vec<(i64, String)> = {
            let mut st = tx
                .prepare("SELECT id, analysis FROM photos WHERE analysis IS NOT NULL")
                .map_err(&failed)?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(&failed)?
                .collect::<rusqlite::Result<_>>()
                .map_err(&failed)?
        };
        let mut given = 0;
        for (id, json) in rows {
            let Some(word) = word_of_analysis(Some(&json)) else {
                continue;
            };
            tx.execute(
                "INSERT OR IGNORE INTO photo_labels (kind, label, photo_id) VALUES ('keyword', ?1, ?2)",
                params![word, id],
            )
            .map_err(&failed)?;
            crate::album::search::reindex(tx, id)?;
            given += 1;
        }
        tx.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, '1')",
            [DONE_KEY],
        )
        .map_err(&failed)?;
        Ok(given)
    })
}

#[cfg(test)]
mod tests;
