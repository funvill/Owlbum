//! The shapes the page and the query engine exchange
//! (docs/05-organising.md, "The `Query`" and "`query_run`"). They are
//! defined here and nowhere else; the page's types are generated from them.
//!
//! The whole shape is declared, including the parts the engine does not run
//! yet: [`super::support`] says which parts those are, and a query that
//! asks for one answers `bad_query`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::media::MediaKind;

/// How the result is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum QueryView {
    /// The grid: sort and stack as asked.
    #[default]
    Grid,
    /// The timeline: the sort is always `date`; the answer carries `groups`.
    Timeline,
    /// The map: every photo that passes, in the chosen sort, never stacked.
    Map,
}

/// The timeline's grouping. Used only by the timeline view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum QueryTimelineUnit {
    /// Month when the dated photos span more than 90 days, else Day.
    #[default]
    Auto,
    /// One heading per day.
    Day,
    /// One heading per month.
    Month,
}

/// The unit a timeline result actually used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum GroupUnit {
    /// One heading per day.
    Day,
    /// One heading per month.
    Month,
}

/// The order of the result (docs/05-organising.md, "Sorting").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum QuerySort {
    /// Effective date, oldest first; photos with no date last.
    #[default]
    Date,
    /// Highest photo score first.
    Score,
    /// Analysed photos first, then most interesting first.
    Interesting,
    /// By main colour, then lightness.
    Colour,
    /// The name order.
    Name,
}

/// What the page sends to `query_run`.
///
/// Its bindings file is `QueryShape.ts`: `Query.ts` would be the same file
/// as the area's `query.ts` on a file system that ignores case.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export_to = "QueryShape.ts")]
pub struct Query {
    /// How the result is shown.
    pub view: QueryView,
    /// The timeline's grouping; ignored by the other views.
    pub timeline_unit: QueryTimelineUnit,
    /// The order.
    pub sort: QuerySort,
    /// The sort's other direction, such as newest first (issue 326).
    /// Photos without a value stay last. Ignored by Main colour and by the
    /// timeline, which have one order.
    #[serde(default)]
    pub reversed: bool,
    /// Stack similar.
    pub stack: bool,
    /// Ids of the stacks shown unfolded.
    pub open_stacks: Vec<i64>,
    /// The filter. A filter that is off is absent.
    pub filter: Filter,
    /// The search text, as `query_parse` returned it.
    pub search: Option<String>,
    /// True while the filter panel is open.
    pub want_facets: bool,
}

/// Star filter values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum StarFilter {
    /// Starred.
    Yes,
    /// Not starred.
    No,
}

/// Title filter values (`has:title`, `no:title`; issue 311).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TitleFilter {
    /// Has a typed title.
    Yes,
    /// Has no typed title.
    No,
}

/// Shape filter values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ShapeFilter {
    /// `height > width`.
    Portrait,
    /// `width > height`.
    Landscape,
}

/// Hidden filter values. Absent: hidden photos are left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum HiddenFilter {
    /// Every photo passes.
    Show,
    /// Only hidden photos pass.
    Only,
}

/// The kinds of photo the media type filter tells apart
/// (docs/05-organising.md, "The list of filters"; owner's feedback, #165).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum KindFilter {
    /// A picture of kind `image` that is not animated.
    Still,
    /// An animated picture: kind `image` with a length.
    Animated,
    /// A camera RAW file.
    Raw,
    /// A video.
    Video,
}

impl KindFilter {
    /// Every kind, in the order the panel and the chips list them.
    pub const ALL: [KindFilter; 4] = [Self::Still, Self::Animated, Self::Raw, Self::Video];
}

/// Which kind of label a tag filter names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TagKind {
    /// A keyword.
    Keyword,
    /// An object label.
    Object,
}

/// One keyword or object a photo must have, or, with `tagger`, a word
/// one tagger gave it (`<tagger name>:value`, issue 285).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub struct TagFilter {
    /// Keyword or object. Not used when `tagger` is set.
    pub kind: TagKind,
    /// The label as typed.
    pub value: String,
    /// The tagger a `<tagger name>:value` word named: the value must then
    /// be one of that tagger's labels (a keyword or an object), or words of
    /// its description. Absent: any tagger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tagger: Option<TaggerRef>,
    /// `object:dog>=2`: the photo must hold at least this many of the
    /// object, as one tagger counted them. Absent: any number. Only for an
    /// object, with no `tagger`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub at_least: Option<u32>,
}

/// A tagger as a tag filter names it: its id, which the album's rows carry,
/// and the name the chip shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub struct TaggerRef {
    pub id: String,
    pub name: String,
}

/// The filters (docs/05-organising.md, "The list of filters"). A filter
/// that is off is absent; `false`, `null` and empty lists count as absent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct Filter {
    /// Starred or not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub star: Option<StarFilter>,
    /// Portrait or landscape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub shape: Option<ShapeFilter>,
    /// Show hidden photos, or only them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hidden: Option<HiddenFilter>,
    /// The first day, `YYYY-MM-DD`, inclusive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from: Option<String>,
    /// The last day, `YYYY-MM-DD`, inclusive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to: Option<String>,
    /// A folder relative to the album root; `""` is the root itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub folder: Option<String>,
    /// Has a place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub has_location: Option<bool>,
    /// Has at least one person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub has_people: Option<bool>,
    /// Has, or lacks, a typed title (issue 311).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<TitleFilter>,
    /// Every listed person is on the photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub people: Option<Vec<String>>,
    /// Every listed tag is present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tags: Option<Vec<TagFilter>>,
    /// At least one quality flag is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub low_quality: Option<bool>,
    /// In a burst.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub near_duplicates: Option<bool>,
    /// The kinds of photo shown; absent shows every kind. "No videos" is
    /// every kind but `video`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kinds: Option<Vec<KindFilter>>,
    /// The file formats shown, as media format registry ids; absent shows
    /// every format. "Only PNGs" is the PNG format alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub formats: Option<Vec<String>>,
}

impl Filter {
    /// The filter with every off value (`false`, an empty list) taken out,
    /// so "absent" has one form.
    #[must_use]
    pub fn normalised(&self) -> Self {
        let on = |b: Option<bool>| b.filter(|&b| b);
        Self {
            has_location: on(self.has_location),
            has_people: on(self.has_people),
            low_quality: on(self.low_quality),
            near_duplicates: on(self.near_duplicates),
            people: self.people.clone().filter(|p| !p.is_empty()),
            tags: self.tags.clone().filter(|t| !t.is_empty()),
            kinds: self.kinds.as_ref().and_then(|kinds| {
                // In the fixed order, once each; none or every kind is no filter.
                let kept: Vec<KindFilter> = KindFilter::ALL
                    .into_iter()
                    .filter(|k| kinds.contains(k))
                    .collect();
                (!kept.is_empty() && kept.len() < KindFilter::ALL.len()).then_some(kept)
            }),
            formats: self.formats.as_ref().and_then(|formats| {
                // Registry order, once each; an id the registry does not know
                // (from another Owlbum) is dropped.
                let kept: Vec<String> = crate::media::FORMATS
                    .iter()
                    .filter(|f| formats.iter().any(|w| w == f.id))
                    .map(|f| f.id.to_owned())
                    .collect();
                (!kept.is_empty()).then_some(kept)
            }),
            ..self.clone()
        }
    }

    /// True when no filter is on.
    pub fn is_empty(&self) -> bool {
        self.normalised() == Self::default()
    }
}

/// A photo and its place in a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub struct PhotoAt {
    /// The photo's id.
    pub id: i64,
    /// Its index in the result's tile list.
    pub index: u32,
}

/// The optional second argument of `query_run`: what to follow from the
/// result the page was showing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Keep {
    /// The token of that result.
    pub token: String,
    /// The current photo.
    pub current: Option<PhotoAt>,
    /// Where a Shift range starts.
    pub anchor_id: Option<i64>,
    /// Every selected photo id.
    pub selection: Vec<i64>,
    /// The photo the grid's place is kept by while rows arrive: the
    /// current photo when it is in view, else the first photo in view;
    /// null to keep nothing (docs/04-browsing.md, "When the result
    /// changes"). May be left out.
    #[serde(default)]
    pub view: Option<PhotoAt>,
}

/// Where the current photo and the selection landed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Kept {
    /// The new current photo; null when the result is empty (or there was
    /// none).
    pub current: Option<PhotoAt>,
    /// The anchor; the current photo when the old anchor is gone.
    pub anchor: Option<PhotoAt>,
    /// The old selection limited to photos still shown, plus the new
    /// current photo.
    pub selection: Vec<i64>,
    /// Where `keep.view` is now, or the photo now in its place when it
    /// left the result (the rule for the current photo); null when none was
    /// given or the result is empty.
    pub view: Option<PhotoAt>,
}

/// One timeline heading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Group {
    /// `2026-07-14`, `2026-07` or `none`.
    pub key: String,
    /// Index of the group's first tile.
    pub start: u32,
    /// Tiles in the group.
    pub count: u32,
    /// Photos in the group, stacks unfolded.
    pub photos: u32,
}

/// One filter chip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Chip {
    /// Stable: `star`, `dates`, `tag:keyword:lake`, `person:Ann`, ...
    pub id: String,
    /// The chip's text.
    pub text: String,
    /// The whole filter as it would be with this chip removed.
    pub remove: Filter,
}

/// Facet counts for the star select.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StarFacets {
    /// Starred.
    pub yes: u32,
    /// Not starred.
    pub no: u32,
}

/// Facet counts for the shape select.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ShapeFacets {
    /// Portrait.
    pub portrait: u32,
    /// Landscape.
    pub landscape: u32,
}

/// The facet count of one folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FolderFacet {
    /// The folder, relative to the album root.
    pub folder: String,
    /// "Top folder" or the path.
    pub label: String,
    /// Photos.
    pub count: u32,
}

/// Facet counts for the kinds of the media type filter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct KindFacets {
    /// Still pictures.
    pub still: u32,
    /// Animated pictures.
    pub animated: u32,
    /// RAW files.
    pub raw: u32,
    /// Videos.
    pub video: u32,
}

/// The facet count of one file format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FormatFacet {
    /// The media format registry's id.
    pub format: String,
    /// The registry's label, such as "PNG".
    pub label: String,
    /// Photos.
    pub count: u32,
}

/// The counts beside the filter panel's options.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Facets {
    /// Stars.
    pub star: StarFacets,
    /// Shape.
    pub shape: ShapeFacets,
    /// Hidden photos passing the other filters.
    pub hidden: u32,
    /// Folders.
    pub folders: Vec<FolderFacet>,
    /// Has location.
    pub has_location: u32,
    /// Has people.
    pub has_people: u32,
    /// Low quality.
    pub low_quality: u32,
    /// Near-duplicates.
    pub near_duplicates: u32,
    /// The kinds of photo.
    pub kinds: KindFacets,
    /// The formats that photos in the scope have, in registry order.
    pub formats: Vec<FormatFacet>,
}

/// What `query_run` answers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct QueryResult {
    /// Names this result for `query_window`, `query_locate` and the rest.
    pub token: String,
    /// The album revision this result was built from.
    pub revision: u64,
    /// Tiles: what `query_window` pages through.
    pub count: u32,
    /// X in "Showing X of Y".
    pub photos: u32,
    /// Y, and the "N photos" figure.
    pub total: u32,
    /// Photos in the scope that are not missing and could be read, hidden
    /// ones included.
    pub album_photos: u32,
    /// Is anything filtered.
    pub filtered: bool,
    /// N in "Filters · N".
    pub panel_count: u32,
    /// One chip per filter that is on.
    pub chips: Vec<Chip>,
    /// Timeline view only: one entry per heading, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub groups: Option<Vec<Group>>,
    /// Timeline view only: the unit actually used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unit: Option<GroupUnit>,
    /// Where the current photo and the selection landed; null when `keep`
    /// was not passed.
    pub kept: Option<Kept>,
    /// Present when `want_facets` was true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub facets: Option<Facets>,
}

/// A tile's stack, on a [`Row`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct RowStack {
    /// The stack's id.
    pub id: i64,
    /// Members passing the filter.
    pub size: u32,
    /// The stack is shown unfolded.
    pub open: bool,
    /// This tile is the face.
    pub face: bool,
    /// This photo's position in the stack, from 1.
    pub place: u32,
}

/// The record `query_window` returns for each tile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct Row {
    /// The photo's id.
    pub id: i64,
    /// Relative to the album root, `/` separators.
    pub rel_path: String,
    /// The file name.
    pub file_name: String,
    /// Builds the `owlbum://thumb` addresses.
    pub thumb_key: String,
    /// Width / height, upright; 1 when the dimensions are not known yet.
    pub aspect: f64,
    /// Image, RAW or video.
    pub kind: MediaKind,
    /// Video length; on kind `image` it marks an animated picture.
    pub duration_ms: Option<u64>,
    /// Starred.
    pub star: bool,
    /// Hidden.
    pub hidden: bool,
    /// The photo score; null draws as "–" (not analysed yet).
    pub score: Option<i32>,
    /// Has a place: a typed location or GPS (the tile's pin; owner's
    /// feedback on 0.2.0, issue 236).
    pub located: bool,
    /// The tile's stack, if it is in one.
    pub stack: Option<RowStack>,
    /// The plan for the stored edit (docs/06-editing-and-file-actions.md,
    /// "How the page gets a plan"); null for none.
    pub edit_plan: Option<crate::edit::EditPlan>,
}

/// What `query_locate` answers when the photo is in the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(untagged)]
pub enum Located {
    /// The photo is a tile at this index.
    At {
        /// The tile's index.
        index: u32,
    },
    /// The photo is folded inside a closed stack.
    Folded {
        /// The id of the closed stack that holds it.
        folded_in: i64,
    },
}
