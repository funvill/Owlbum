//! Query words in the search box (docs/05-organising.md, "Query words in
//! the search box").
//!
//! The page sends the box's text and shows what comes back; it has no table
//! of keys of its own. [`parse`] does the work over any [`Names`], so the
//! rules are tested without an album; [`parse_box`] is `query_parse` over
//! an open album.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::filter::day_of;
use super::search::words;
use super::shape::{
    Filter, HiddenFilter, KindFilter, ShapeFilter, StarFilter, TagFilter, TagKind, TaggerRef,
    TitleFilter,
};
use crate::album::{Album, sqlite_error};
use crate::error::AppResult;
use crate::text;
use crate::text::query::words as hint;

/// What `query_parse` answers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct ParsedBox {
    /// True when at least one word became a filter.
    pub taken: bool,
    /// Single-value filters to set. Never holds people or tags.
    pub set: Filter,
    /// Tags to add to the filter's list; none already in it.
    pub add_tags: Vec<TagFilter>,
    /// People to add, in their stored spelling; none already in it.
    pub add_people: Vec<String>,
    /// What the box should now hold.
    pub rest: String,
    /// The search text to use; null when empty.
    pub search: Option<String>,
    /// The message for the hint line, or null.
    pub error: Option<String>,
}

/// The names a `folder:`, `person:` or `<tagger name>:` word is checked
/// against. Asked only when the box holds such a word.
pub trait Names {
    /// The scope's own folder, and every folder in the scope that holds a
    /// photo, each relative to the album root.
    fn folders(&mut self) -> (String, Vec<String>);
    /// Every person's stored name.
    fn people(&mut self) -> Vec<String>;
    /// This computer's taggers, in list order: the names a `<tagger
    /// name>:value` word is matched against first (issue 285).
    fn taggers(&mut self) -> Vec<TaggerRef>;
    /// The album's other taggers, each under the name stored with its
    /// newest result: asked only when no tagger of this computer matched.
    fn album_taggers(&mut self) -> Vec<TaggerRef>;
}

/// The known keys, in lower case.
pub const KEYS: [&str; 14] = [
    "star", "shape", "hidden", "from", "to", "folder", "has", "is", "tag", "object", "person",
    "kind", "no", "format",
];

/// The kind a `kind:` or `no:` value names, singular or plural, in any case.
fn kind_named(value: &str) -> Option<KindFilter> {
    let v = value.trim().to_lowercase();
    let v = v
        .strip_suffix('s')
        .filter(|s| *s == "still" || *s == "video")
        .unwrap_or(&v);
    match v {
        "still" => Some(KindFilter::Still),
        "animated" => Some(KindFilter::Animated),
        "raw" => Some(KindFilter::Raw),
        "video" => Some(KindFilter::Video),
        _ => None,
    }
}

/// The registry id of the format a `format:` value names: its id, one of
/// its extensions (with or without the dot) or its label, in any case.
fn format_named(value: &str) -> Option<&'static str> {
    let v = value.trim();
    let v = v.strip_prefix('.').unwrap_or(v);
    crate::media::FORMATS
        .iter()
        .find(|f| {
            f.id.eq_ignore_ascii_case(v)
                || f.label.eq_ignore_ascii_case(v)
                || f.extensions
                    .iter()
                    .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(v))
        })
        .map(|f| f.id)
}

/// A word's key and its value with the quotes taken off, or None when the
/// word has no `:` or nothing before it.
fn split(word: &str) -> Option<(&str, &str)> {
    let (key, value) = word.split_once(':')?;
    if key.is_empty() {
        return None;
    }
    let value = value
        .strip_prefix('"')
        .map_or(value, |v| v.strip_suffix('"').unwrap_or(v));
    Some((key, value))
}

/// An `object:` value's label and, after `>=`, the least number of them:
/// `dog>=2`, `"stop sign">=2` (issue 330).
fn split_count(value: &str) -> Result<(&str, Option<u32>), String> {
    let Some((label, n)) = value.rsplit_once(">=") else {
        return Ok((value, None));
    };
    match n.trim().parse() {
        Ok(n) if n > 0 => Ok((label.strip_suffix('"').unwrap_or(label), Some(n))),
        _ => Err(hint::OBJECT_COUNT.to_owned()),
    }
}

/// The built-in key `key` names, in any case.
fn known(key: &str) -> Option<&'static str> {
    if !key.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    KEYS.iter().find(|k| k.eq_ignore_ascii_case(key)).copied()
}

/// What a word's key names.
enum Key {
    /// A built-in key.
    Known(&'static str),
    /// A tagger, by its name (issue 285).
    Tagger(TaggerRef),
}

/// The folder `value` names: matched without regard to case against each
/// folder's path from the album root, or from the scope's folder. `top` is
/// the scope's folder, when it holds a photo.
fn find_folder(names: &mut dyn Names, value: &str) -> Option<String> {
    let (top, folders) = names.folders();
    if value.eq_ignore_ascii_case("top") {
        return folders.contains(&top).then_some(top);
    }
    let want = value.to_lowercase();
    let below = |f: &str| -> Option<String> {
        if top.is_empty() {
            return None;
        }
        f.strip_prefix(top.as_str())?
            .strip_prefix('/')
            .map(str::to_lowercase)
    };
    folders
        .iter()
        .find(|f| f.to_lowercase() == want)
        .or_else(|| folders.iter().find(|f| below(f).as_deref() == Some(&want)))
        .cloned()
}

/// The parse in progress.
struct Parse<'a> {
    filter: &'a Filter,
    names: &'a mut dyn Names,
    out: ParsedBox,
    /// A `kind:` word was taken: the next one adds its kind to the list.
    kind_word: bool,
    /// This computer's taggers, read the first time a word's key is not
    /// built in.
    taggers: Option<Vec<TaggerRef>>,
    /// The album's taggers, read the first time no tagger of this
    /// computer matched.
    album_taggers: Option<Vec<TaggerRef>>,
}

impl Parse<'_> {
    /// What `word`'s key names and its value, or None when the word is
    /// plain text. Built-in keys win; any other key is matched without
    /// regard to case against the taggers' names, with the quotes around a
    /// name that has spaces taken off (`"bird id":heron`).
    fn key<'w>(&mut self, word: &'w str) -> Option<(Key, &'w str)> {
        let (key, value) = split(word)?;
        if let Some(k) = known(key) {
            return Some((Key::Known(k), value));
        }
        let name = key
            .strip_prefix('"')
            .and_then(|k| k.strip_suffix('"'))
            .unwrap_or(key)
            .trim()
            .to_lowercase();
        if name.is_empty() || name.contains('"') {
            return None;
        }
        let names = &mut *self.names;
        let own = self.taggers.get_or_insert_with(|| names.taggers());
        let found = match own.iter().find(|t| t.name.to_lowercase() == name) {
            Some(t) => t,
            None => {
                let album = self.album_taggers.get_or_insert_with(|| {
                    let mut album = names.album_taggers();
                    album.retain(|t| !own.iter().any(|o| o.id == t.id));
                    album
                });
                album.iter().find(|t| t.name.to_lowercase() == name)?
            }
        };
        Some((Key::Tagger(found.clone()), value))
    }

    /// Applies one `<tagger name>:value` word: adds the tag unless the
    /// filter already holds it.
    fn apply_tagger(&mut self, tagger: TaggerRef, value: &str) -> Result<(), String> {
        let value = value.trim();
        if value.is_empty() {
            return Err(hint::tagger(&tagger.name));
        }
        let lower = value.to_lowercase();
        let had = self
            .filter
            .tags
            .iter()
            .flatten()
            .chain(&self.out.add_tags)
            .any(|t| {
                t.tagger.as_ref().is_some_and(|h| h.id == tagger.id)
                    && t.value.trim().to_lowercase() == lower
            });
        if !had {
            self.out.add_tags.push(TagFilter {
                kind: TagKind::Keyword,
                value: value.to_owned(),
                tagger: Some(tagger),
                at_least: None,
            });
        }
        Ok(())
    }

    /// Applies one word with a known key. Err holds the hint when the value
    /// is bad.
    fn apply(&mut self, key: &str, value: &str) -> Result<(), String> {
        let fixed = |options: &[&str], hint: &str| -> Result<usize, String> {
            options
                .iter()
                .position(|o| o.eq_ignore_ascii_case(value))
                .ok_or_else(|| hint.to_owned())
        };
        let set = &mut self.out.set;
        match key {
            "star" => {
                set.star =
                    Some([StarFilter::Yes, StarFilter::No][fixed(&["yes", "no"], hint::STAR)?]);
            }
            "shape" => {
                set.shape = Some(
                    [ShapeFilter::Portrait, ShapeFilter::Landscape]
                        [fixed(&["portrait", "landscape"], hint::SHAPE)?],
                );
            }
            "hidden" => {
                set.hidden = Some(
                    [HiddenFilter::Show, HiddenFilter::Only]
                        [fixed(&["show", "only"], hint::HIDDEN)?],
                );
            }
            "from" | "to" => {
                let is_from = key == "from";
                if day_of(value).is_none() {
                    return Err(if is_from { hint::FROM } else { hint::TO }.to_owned());
                }
                let value = value.to_owned();
                let other = if is_from {
                    set.to.clone().or_else(|| self.filter.to.clone())
                } else {
                    set.from.clone().or_else(|| self.filter.from.clone())
                };
                let out_of_order =
                    other.is_some_and(|o| if is_from { value > o } else { value < o });
                if out_of_order {
                    return Err(hint::FROM_AFTER_TO.to_owned());
                }
                if is_from {
                    set.from = Some(value);
                } else {
                    set.to = Some(value);
                }
            }
            "folder" => {
                let folder =
                    find_folder(self.names, value).ok_or_else(|| hint::no_folder(value))?;
                self.out.set.folder = Some(folder);
            }
            "has" => match fixed(&["location", "people", "title"], hint::HAS)? {
                0 => set.has_location = Some(true),
                1 => set.has_people = Some(true),
                _ => set.title = Some(TitleFilter::Yes),
            },
            "is" => match fixed(&["lowquality", "duplicate"], hint::IS)? {
                0 => set.low_quality = Some(true),
                _ => set.near_duplicates = Some(true),
            },
            "kind" => {
                let kind = kind_named(value).ok_or_else(|| hint::KIND.to_owned())?;
                let mut kinds = if self.kind_word {
                    set.kinds.clone().unwrap_or_default()
                } else {
                    Vec::new()
                };
                if !kinds.contains(&kind) {
                    kinds.push(kind);
                }
                kinds.sort_unstable();
                set.kinds = Some(kinds);
                self.kind_word = true;
            }
            // `no:title` is the one `no:` word that is not a kind (issue 311).
            "no" if value.trim().eq_ignore_ascii_case("title") => {
                set.title = Some(TitleFilter::No);
            }
            "no" => {
                let kind = kind_named(value).ok_or_else(|| hint::KIND.to_owned())?;
                let had = set
                    .kinds
                    .clone()
                    .or_else(|| self.filter.kinds.clone())
                    .unwrap_or_else(|| KindFilter::ALL.to_vec());
                let kinds: Vec<KindFilter> = had.into_iter().filter(|k| *k != kind).collect();
                if kinds.is_empty() {
                    return Err(hint::KIND.to_owned());
                }
                set.kinds = Some(kinds);
            }
            "format" => {
                let id = format_named(value).ok_or_else(|| hint::no_format(value))?;
                let mut formats = set
                    .formats
                    .clone()
                    .or_else(|| self.filter.formats.clone())
                    .unwrap_or_default();
                if !formats.iter().any(|f| f == id) {
                    formats.push(id.to_owned());
                }
                set.formats = Some(formats);
            }
            "tag" | "object" => {
                let (kind, bad) = if key == "tag" {
                    (TagKind::Keyword, hint::TAG)
                } else {
                    (TagKind::Object, hint::OBJECT)
                };
                let (value, at_least) = if key == "object" {
                    split_count(value)?
                } else {
                    (value, None)
                };
                let value = value.trim();
                if value.is_empty() {
                    return Err(bad.to_owned());
                }
                let lower = value.to_lowercase();
                let had = self
                    .filter
                    .tags
                    .iter()
                    .flatten()
                    .chain(&self.out.add_tags)
                    .any(|t| {
                        t.tagger.is_none()
                            && t.kind == kind
                            && t.at_least == at_least
                            && t.value.trim().to_lowercase() == lower
                    });
                if !had {
                    self.out.add_tags.push(TagFilter {
                        kind,
                        value: value.to_owned(),
                        tagger: None,
                        at_least,
                    });
                }
            }
            _ => {
                // person
                let value = value.trim();
                let lower = value.to_lowercase();
                let name = (!value.is_empty())
                    .then(|| {
                        self.names
                            .people()
                            .into_iter()
                            .find(|n| n.to_lowercase() == lower)
                    })
                    .flatten()
                    .ok_or_else(|| hint::no_person(value))?;
                let had = self
                    .filter
                    .people
                    .iter()
                    .flatten()
                    .chain(&self.out.add_people)
                    .any(|n| n.to_lowercase() == lower);
                if !had {
                    self.out.add_people.push(name);
                }
            }
        }
        Ok(())
    }
}

/// Parses the box's `text`. With `last` false (typing) the unfinished last
/// word, the text after the last space outside quotes, is left alone; with
/// `last` true (Enter) it is parsed too. `filter` is the filter the page
/// holds, for the order of `from` and `to` and for tags and people already
/// in it.
pub fn parse(text: &str, last: bool, filter: &Filter, names: &mut dyn Names) -> ParsedBox {
    let all = words(text);
    let quoted = text.chars().filter(|&c| c == '"').count() % 2 == 1;
    let unfinished =
        (!last && !all.is_empty() && (quoted || !text.ends_with(' '))).then(|| all[all.len() - 1]);
    let finished = &all[..all.len() - usize::from(unfinished.is_some())];

    let mut p = Parse {
        filter,
        names,
        out: ParsedBox::default(),
        kind_word: false,
        taggers: None,
        album_taggers: None,
    };
    let mut kept: Vec<&str> = Vec::new();
    for (i, &word) in finished.iter().enumerate() {
        // "person:Ann and person:Bo": the word only joins the filters.
        if word.eq_ignore_ascii_case("and")
            && [i.checked_sub(1), Some(i + 1)]
                .into_iter()
                .flatten()
                .filter_map(|n| finished.get(n))
                .any(|w| p.key(w).is_some())
        {
            p.out.taken = true;
            continue;
        }
        let Some((key, value)) = p.key(word) else {
            kept.push(word);
            continue;
        };
        let applied = match key {
            Key::Known(key) => p.apply(key, value),
            Key::Tagger(tagger) => p.apply_tagger(tagger, value),
        };
        match applied {
            Ok(()) => p.out.taken = true,
            Err(why) => {
                kept.push(word);
                p.out.error.get_or_insert_with(|| hint::error(word, &why));
            }
        }
    }
    let unfinished_text = unfinished.filter(|w| p.key(w).is_none());
    let mut out = p.out;

    let mut search: Vec<&str> = kept.clone();
    search.extend(unfinished_text);
    let search = search.join(" ");
    out.search = (!search.trim().is_empty()).then(|| search.trim().to_owned());

    let mut rest = kept.join(" ");
    match unfinished {
        Some(w) => {
            if !rest.is_empty() {
                rest.push(' ');
            }
            rest.push_str(w);
        }
        // Typing goes on after a space, so the box keeps one.
        None if !last && !rest.is_empty() => rest.push(' '),
        None => {}
    }
    out.rest = rest.trim_start().to_owned();
    if last {
        out.rest = out.rest.trim_end().to_owned();
    }
    out
}

/// The folders, people and taggers of an open album, read the first time
/// a word asks.
struct AlbumNames<'a> {
    album: &'a Album,
    /// This computer's taggers, in list order, read when a word asks.
    taggers: &'a dyn Fn() -> Vec<TaggerRef>,
    failed: Option<crate::error::AppError>,
}

impl Names for AlbumNames<'_> {
    fn folders(&mut self) -> (String, Vec<String>) {
        self.album.index().read(|v| {
            // The index counts each folder's photos: a pass over 100,000
            // photos took about 1.5 ms of `query_parse`'s 2 (issue 162).
            let mut folders: Vec<String> = (0..v.folder_count())
                .filter_map(|f| u32::try_from(f).ok())
                .filter(|&f| v.folder_has_photos(f))
                .map(|f| v.folder(f).to_owned())
                .collect();
            folders.sort_unstable();
            (v.scope().to_owned(), folders)
        })
    }

    fn people(&mut self) -> Vec<String> {
        let read = self.album.db().read(|conn| {
            let failed = sqlite_error(text::query::READING_ROWS);
            let mut stmt = conn
                .prepare_cached("SELECT name FROM people ORDER BY name")
                .map_err(&failed)?;
            let names = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(&failed)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(&failed)?;
            Ok(names)
        });
        read.unwrap_or_else(|e| {
            self.failed = Some(e);
            Vec::new()
        })
    }

    fn taggers(&mut self) -> Vec<TaggerRef> {
        (self.taggers)()
    }

    fn album_taggers(&mut self) -> Vec<TaggerRef> {
        let read = self.album.db().read(|conn| {
            let failed = sqlite_error(text::query::READING_ROWS);
            // Before version 4 (an older album read view-only) the part
            // was the tagger and no name was kept.
            let sql = if crate::album::schema::version(conn)? < 4 {
                "SELECT part, part, max(made_at) FROM tags GROUP BY part ORDER BY part"
            } else {
                "SELECT tagger, tagger_name, max(made_at) FROM tags GROUP BY tagger ORDER BY tagger"
            };
            let mut stmt = conn.prepare_cached(sql).map_err(&failed)?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(TaggerRef {
                        id: r.get(0)?,
                        name: r.get(1)?,
                    })
                })
                .map_err(&failed)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(&failed)?;
            // The album's photo info fields that are on come first: a
            // field's name is a key too (issue 311).
            let mut all = field_keys(conn).map_err(&failed)?;
            all.extend(rows);
            Ok(all)
        });
        read.unwrap_or_else(|e| {
            self.failed = Some(e);
            Vec::new()
        })
    }
}

/// The album's photo info fields that are on, as the keys a `<field
/// name>:value` word can name: Title, Notes and Place under those words,
/// the owner's own under their names. None in an album from before fields.
fn field_keys(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<TaggerRef>> {
    use crate::info::fields::{self, NOTES, PLACE_NAME, TITLE};
    if crate::album::schema::version(conn).unwrap_or(0) < 7 {
        return Ok(Vec::new());
    }
    Ok(fields::load(conn)?
        .into_iter()
        .filter(|f| f.enabled)
        .map(|f| TaggerRef {
            name: match f.id.as_str() {
                TITLE => text::query::FIELD_TITLE.to_owned(),
                NOTES => text::query::FIELD_NOTES.to_owned(),
                PLACE_NAME => text::query::FIELD_PLACE.to_owned(),
                _ => f.name,
            },
            id: format!("{}{}", super::filter::FIELD, f.id),
        })
        .collect())
}

/// `query_parse` over an open album. `taggers` reads this computer's
/// tagger list, in order; it is called only when a word's key is not
/// built in.
pub fn parse_box(
    album: &Album,
    text: &str,
    last: bool,
    filter: &Filter,
    taggers: &dyn Fn() -> Vec<TaggerRef>,
) -> AppResult<ParsedBox> {
    let filter = filter.normalised();
    let mut names = AlbumNames {
        album,
        taggers,
        failed: None,
    };
    let parsed = parse(text, last, &filter, &mut names);
    match names.failed {
        Some(e) => Err(e),
        None => Ok(parsed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An album whose top folder is the root, with `day 2` and `Trip/Day`,
    /// and the people Ann and Bo.
    struct Fake {
        asked: usize,
    }

    impl Names for Fake {
        fn folders(&mut self) -> (String, Vec<String>) {
            self.asked += 1;
            (
                String::new(),
                vec![String::new(), "Day 2".into(), "Trip/Day".into()],
            )
        }
        fn people(&mut self) -> Vec<String> {
            self.asked += 1;
            vec!["Ann".into(), "Bo".into()]
        }
        fn taggers(&mut self) -> Vec<TaggerRef> {
            self.asked += 1;
            vec![tagger("species", "Species"), tagger("t-1", "Bird ID")]
        }
        fn album_taggers(&mut self) -> Vec<TaggerRef> {
            self.asked += 1;
            // An old name of a tagger this computer has, and a tagger it
            // does not have.
            vec![tagger("species", "Birds"), tagger("t-2", "Plants")]
        }
    }

    fn tagger(id: &str, name: &str) -> TaggerRef {
        TaggerRef {
            id: id.into(),
            name: name.into(),
        }
    }

    fn run(text: &str, last: bool) -> ParsedBox {
        parse(text, last, &Filter::default(), &mut Fake { asked: 0 })
    }

    #[test]
    fn and_between_filter_words_is_not_searched_for() {
        for (text, last) in [
            ("person:ann and person:bo", true),
            ("person:ann AND person:bo ", false),
        ] {
            let r = run(text, last);
            assert_eq!(r.add_people, ["Ann", "Bo"]);
            assert_eq!((r.search, r.rest.as_str()), (None, ""));
        }
        // The first name became a chip when its space was typed.
        assert_eq!(run("and person:bo ", false).search, None);
        // Between plain words it stays in the box; the search leaves it out.
        assert_eq!(run("salt and pepper", true).rest, "salt and pepper");
    }

    #[test]
    fn media_type_words_set_kinds_and_formats() {
        let r = run("kind:video", true);
        assert_eq!(r.set.kinds, Some(vec![KindFilter::Video]));
        let r = run("KIND:Videos kind:raw", true);
        assert_eq!(r.set.kinds, Some(vec![KindFilter::Raw, KindFilter::Video]));
        let r = run("no:videos", true);
        assert_eq!(
            r.set.kinds,
            Some(vec![
                KindFilter::Still,
                KindFilter::Animated,
                KindFilter::Raw
            ])
        );
        // `no:` takes a kind away from the filter the page holds.
        let held = Filter {
            kinds: Some(vec![KindFilter::Still, KindFilter::Video]),
            ..Filter::default()
        };
        let r = parse("no:video", true, &held, &mut Fake { asked: 0 });
        assert_eq!(r.set.kinds, Some(vec![KindFilter::Still]));
        // Leaving out every kind would show nothing.
        let only = Filter {
            kinds: Some(vec![KindFilter::Still]),
            ..Filter::default()
        };
        let r = parse("no:still", true, &only, &mut Fake { asked: 0 });
        assert!(!r.taken);
        assert!(r.error.is_some());

        let r = run("format:PNG", true);
        assert_eq!(r.set.formats, Some(vec!["png".to_owned()]));
        let r = run("format:.png beach", true);
        assert_eq!(r.set.formats, Some(vec!["png".to_owned()]));
        assert_eq!(r.search.as_deref(), Some("beach"));
        let r = run("format:nope kind:cartoon", true);
        assert!(!r.taken);
        assert_eq!(
            r.error.as_deref(),
            Some(r#""format:nope" isn't a filter: no format named nope"#)
        );
    }

    fn tag(kind: TagKind, value: &str) -> TagFilter {
        TagFilter {
            kind,
            value: value.to_owned(),
            tagger: None,
            at_least: None,
        }
    }

    fn by(id: &str, name: &str, value: &str) -> TagFilter {
        TagFilter {
            kind: TagKind::Keyword,
            value: value.to_owned(),
            tagger: Some(tagger(id, name)),
            at_least: None,
        }
    }

    #[test]
    fn a_tagger_name_searches_that_tagger() {
        let r = run("species:heron lake ", false);
        assert!(r.taken);
        assert_eq!(r.add_tags, [by("species", "Species", "heron")]);
        assert_eq!(r.search.as_deref(), Some("lake"));
        // Any case; a name with spaces in quotes; a quoted value.
        let r = run(r#"SPECIES:"great blue heron" "bird id":Owl "#, false);
        assert_eq!(
            r.add_tags,
            [
                by("species", "Species", "great blue heron"),
                by("t-1", "Bird ID", "Owl")
            ]
        );
        // The same tagger and value twice is added once; tag:'s same word
        // is a different filter.
        let r = run("species:heron Species:HERON tag:heron ", false);
        assert_eq!(
            r.add_tags,
            [
                by("species", "Species", "heron"),
                tag(TagKind::Keyword, "heron")
            ]
        );
        let held = Filter {
            tags: Some(vec![by("species", "Species", "Heron")]),
            ..Filter::default()
        };
        let r = parse("species:heron ", false, &held, &mut Fake { asked: 0 });
        assert!(r.taken && r.add_tags.is_empty());
        // An empty value is a bad value with the tagger's own hint.
        let r = run("species: ", false);
        assert!(!r.taken);
        assert_eq!(
            r.error.as_deref(),
            Some(r#""species:" isn't a filter: try Species:<word>"#)
        );
        // A tagger only the album has, by its stored name; a tagger of
        // this computer is not found by an old stored name.
        let r = run("plants:fern ", false);
        assert_eq!(r.add_tags, [by("t-2", "Plants", "fern")]);
        // A key that names no tagger stays plain text, with no error.
        let r = run("birds:owl ", false);
        assert!(!r.taken && r.error.is_none());
        assert_eq!(r.search.as_deref(), Some("birds:owl"));
        // While typing, an unfinished tagger word is no search text yet.
        assert_eq!(
            run("lake species:her", false).search.as_deref(),
            Some("lake")
        );
    }

    #[test]
    fn the_examples_of_the_doc() {
        let r = run("star:yes lake shape:Portrait", true);
        assert!(r.taken);
        assert_eq!(r.set.star, Some(StarFilter::Yes));
        assert_eq!(r.set.shape, Some(ShapeFilter::Portrait));
        assert_eq!(
            (r.rest.as_str(), r.search.as_deref(), r.error),
            ("lake", Some("lake"), None)
        );

        let r = run("HAS:People ", false);
        assert_eq!(r.set.has_people, Some(true));
        assert_eq!((r.rest.as_str(), r.search), ("", None));

        let r = run(r#"folder:"day 2" "#, false);
        assert_eq!(
            r.set.folder.as_deref(),
            Some("Day 2"),
            "the folder's own spelling"
        );

        let r = run("tag:Lake object:boat ", false);
        assert_eq!(
            r.add_tags,
            [tag(TagKind::Keyword, "Lake"), tag(TagKind::Object, "boat")]
        );

        let some = |value: &str, n: u32| TagFilter {
            at_least: Some(n),
            ..tag(TagKind::Object, value)
        };
        let r = run(r#"object:Dog>=2 object:"stop sign">=3 object:dog "#, false);
        assert_eq!(
            r.add_tags,
            [
                some("Dog", 2),
                some("stop sign", 3),
                tag(TagKind::Object, "dog")
            ]
        );
        // A keyword has no count, so its words are taken as they are.
        let r = run("tag:a>=2 ", false);
        assert_eq!(r.add_tags, [tag(TagKind::Keyword, "a>=2")]);

        let r = run("person:ann ", false);
        assert_eq!(r.add_people, ["Ann"]);

        let r = run("from:2024-06-01 to:2024-06-30 ", false);
        assert_eq!(r.set.from.as_deref(), Some("2024-06-01"));
        assert_eq!(r.set.to.as_deref(), Some("2024-06-30"));

        let r = run("star:maybe lake", true);
        assert!(!r.taken);
        assert_eq!(
            r.error.as_deref(),
            Some(r#""star:maybe" isn't a filter: try star:yes or star:no"#)
        );
        assert_eq!(r.search.as_deref(), Some("star:maybe lake"));

        let r = run("folder:nowhere ", false);
        assert!(!r.taken);
        assert_eq!(
            r.error.as_deref(),
            Some(r#""folder:nowhere" isn't a filter: no folder named nowhere"#)
        );

        let r = run("star:yes shape:por", false);
        assert_eq!(r.set.star, Some(StarFilter::Yes));
        assert_eq!(r.set.shape, None);
        assert_eq!(
            (r.rest.as_str(), r.search, r.error),
            ("shape:por", None, None)
        );
    }

    #[test]
    fn the_parsing_rules() {
        // Unknown keys are plain text and stay, with no error.
        let r = run("http://x a:b ", false);
        assert!(!r.taken && r.error.is_none());
        assert_eq!(r.search.as_deref(), Some("http://x a:b"));
        // The later single-value word wins.
        assert_eq!(
            run("star:yes star:no ", false).set.star,
            Some(StarFilter::No)
        );
        // The same tag or person twice is added once.
        assert_eq!(run("tag:lake tag:LAKE ", false).add_tags.len(), 1);
        assert_eq!(run("person:ann person:Ann ", false).add_people, ["Ann"]);
        // The first bad word sets the error.
        let r = run("star:x shape:y ", false);
        assert!(r.error.unwrap().contains("star:x"));
        // A space inside an open quote does not finish the word.
        let r = run(r#"folder:"Day "#, false);
        assert!(!r.taken && r.error.is_none());
        assert_eq!(r.rest, r#"folder:"Day "#);
        assert_eq!(
            run(r#"folder:"Day 2" "#, false).set.folder.as_deref(),
            Some("Day 2")
        );
        // Typing goes on after a taken word.
        assert_eq!(run("lake star:yes ", false).rest, "lake ");
        // An unfinished word with a known key is no search text yet.
        assert_eq!(run("lake star:ye", false).search.as_deref(), Some("lake"));
        assert_eq!(
            run("lake star:ye", true).search.as_deref(),
            Some("lake star:ye")
        );
    }

    #[test]
    fn values_are_checked() {
        for (text, want) in [
            ("from:2024-02-30", "try from:YYYY-MM-DD"),
            ("to:2024-6-1", "try to:YYYY-MM-DD"),
            ("has:gps", "try has:location, has:people or has:title"),
            ("is:ugly", "try is:lowquality or is:duplicate"),
            ("hidden:no", "try hidden:show or hidden:only"),
            (r#"tag:"  ""#, "try tag:<word>"),
            ("object:", "try object:<word>"),
            ("object:>=2", "try object:<word>"),
            ("object:dog>=", "try object:dog>=2"),
            ("object:dog>=0", "try object:dog>=2"),
            ("object:dog>=two", "try object:dog>=2"),
            ("person:zed", "no person named zed"),
            ("from:2024-07-01 to:2024-06-01", "from must not be after to"),
        ] {
            let r = run(text, true);
            assert!(
                r.error.as_deref().is_some_and(|e| e.ends_with(want)),
                "{text}: {:?}",
                r.error
            );
        }
        let r = run(
            "is:LowQuality is:duplicate has:location hidden:Only ",
            false,
        );
        assert_eq!(r.set.low_quality, Some(true));
        assert_eq!(r.set.near_duplicates, Some(true));
        assert_eq!(r.set.has_location, Some(true));
        assert_eq!(r.set.hidden, Some(HiddenFilter::Only));
        // `from` is checked against the filter the page holds too.
        let held = Filter {
            to: Some("2024-01-01".into()),
            ..Filter::default()
        };
        let r = parse("from:2024-02-01 ", false, &held, &mut Fake { asked: 0 });
        assert!(!r.taken && r.error.unwrap().ends_with("from must not be after to"));
        // Tags and people already in the filter are not added again.
        let held = Filter {
            tags: Some(vec![tag(TagKind::Keyword, "Lake")]),
            people: Some(vec!["Ann".into()]),
            ..Filter::default()
        };
        let r = parse("tag:lake person:ANN ", false, &held, &mut Fake { asked: 0 });
        assert!(r.taken && r.add_tags.is_empty() && r.add_people.is_empty());
    }

    #[test]
    fn folder_top_and_paths() {
        assert_eq!(run("folder:TOP ", false).set.folder.as_deref(), Some(""));
        assert_eq!(
            run("folder:trip/day ", false).set.folder.as_deref(),
            Some("Trip/Day")
        );
        assert!(
            run("folder:Trip ", false).error.is_some(),
            "a folder that holds no photo"
        );
    }

    #[test]
    fn names_are_read_only_when_a_word_needs_them() {
        let mut names = Fake { asked: 0 };
        parse(
            "star:yes lake tag:x ",
            false,
            &Filter::default(),
            &mut names,
        );
        assert_eq!(names.asked, 0);
        // This computer's taggers are read once, however many words ask,
        // and the album's only when none of them matched.
        parse(
            r#"species:x "bird id":y "#,
            false,
            &Filter::default(),
            &mut names,
        );
        assert_eq!(names.asked, 1);
        names.asked = 0;
        parse("a:b c:d species:x ", false, &Filter::default(), &mut names);
        assert_eq!(names.asked, 2);
    }
}
