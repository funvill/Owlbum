// Text shown by the organise feature (src/features/organise).
// docs/05-organising.md, "Star and hide", "Sorting", "The filter bar" and "Undo".

import { formatNumber } from "./i18n/locale";

/** A whole number with digit grouping: 2,140. */
function group(n: number): string {
  return formatNumber(n);
}

export const organiseText = {
  /** The filter bar (docs/05-organising.md, "The filter bar"). */
  bar: {
    label: "Filter photos",
    /** The Sort control, beside the view switch while the grid is the view. */
    sort: "Sort",
    stack: "Stack similar",
    stackTip: "Show the near-identical shots of a burst as one photo",
    /** The Filters button: "Filters", or "Filters · N" while N panel filters are on. */
    filters: (n: number) => (n > 0 ? `Filters · ${n}` : "Filters"),
    /** "2,140 photos" while no filter is on. */
    count: (n: number) => (n === 1 ? "1 photo" : `${group(n)} photos`),
    /** The count in a narrow window: the number alone, "2,140"; the unit is kept for screen readers. */
    countShort: (n: number) => group(n),
    countUnit: (n: number) => (n === 1 ? " photo" : " photos"),
  },
  /** The search box and its hint line, in the top bar (docs/05-organising.md, "The search box"). */
  search: {
    /** The search landmark around the box. */
    region: "Photo search",
    label: "Search photos",
    placeholder: "Search names, people, places, notes and keywords",
    try: "Try",
    examples: ["star:yes", "shape:portrait", "from:2024-06-01", "has:people", "tag:lake"],
    /** The box's tooltip in a narrow window, where the hint row is hidden. */
    tooltip: "Try star:yes shape:portrait from:2024-06-01 has:people tag:lake",
    /** After the examples: opens the search help page in the browser (issue 269). */
    more: "More…",
    moreTip: "Every search word, with examples, on Owlbum's website",
  },
  /** The filtered row (docs/05-organising.md, "The filtered row"). */
  filtered: {
    label: "Active filters",
    showing: (x: number, y: number) => `Showing ${group(x)} of ${group(y)}`,
    clear: "Clear filters",
    remove: (chip: string) => `Remove filter ${chip}`,
    removeTip: "Remove this filter",
  },
  /** The filter panel (docs/05-organising.md, "The filter panel"). */
  panel: {
    label: "Filters",
    groups: {
      photo: "Photo",
      type: "Type",
      when: "When",
      where: "Where",
      content: "Content",
      quality: "Quality",
    },
    /** The media type filter's kinds (owner's feedback, issue 165). */
    kinds: { still: "Stills", animated: "Animated", raw: "RAW", video: "Videos" },
    kindsLabel: "Kinds shown",
    formatsLabel: "Only these formats",
    noFormats: "No formats to list yet.",
    stars: "Stars",
    starOptions: { all: "All", yes: "Starred", no: "Not starred" },
    shape: "Shape",
    shapeOptions: { any: "Any", portrait: "Portrait", landscape: "Landscape" },
    hidden: "Hidden",
    hiddenOptions: { leave: "Leave out", show: "Show", only: "Only" },
    from: "From",
    to: "To",
    folder: "Folder",
    allFolders: "All folders",
    hasLocation: "Has location",
    hasPeople: "Has named people",
    /** Under "Has named people (0)" (issue 328). */
    noPeople: "Names are the ones you add in the details, or that were already in the files. Owlbum does not recognise faces.",
    lowQuality: "Low quality",
    nearDuplicates: "Near-duplicates",
    noContent: "Pick a keyword in a tagger's section of the details, or type tag:word in the search box.",
    /** A `<tagger name>:value` tag (issue 285). */
    taggerTag: (name: string, value: string) => `${name}: ${value}`,
    /** An option with its facet: "Starred (312)"; no count while none is known. */
    counted: (label: string, n: number | undefined) => (n === undefined ? label : `${label} (${group(n)})`),
  },
  /** The Sort control's options, in their order (docs/05-organising.md, "Sorting"). */
  sorts: {
    date: "Date taken",
    score: "Photo score",
    interesting: "Most interesting",
    colour: "Main colour",
    name: "File name",
  },
  /** Which way each sort runs: its own direction, then the other (issue 326). Main colour has one order. */
  directions: {
    date: ["Oldest first", "Newest first"],
    score: ["Highest first", "Lowest first"],
    interesting: ["Most first", "Least first"],
    colour: null,
    name: ["A to Z", "Z to A"],
  } as Record<string, readonly [string, string] | null>,
  /** The direction button's tooltip: what a press does. */
  turnTo: (direction: string) => `Change to: ${direction}`,
  /** The mark that plays after a key changed a photo's star or hidden flag. */
  mark: {
    starred: "Starred",
    unstarred: "Star removed",
    hidden: "Hidden",
    unhidden: "Shown again",
  },
  /** The score toast when no target changed (docs/05-organising.md, "Nudges"). */
  nudgeLimit: "Can't nudge any further",
  /** The undo toasts (docs/05-organising.md, "What `album_undo` does"). */
  undo: {
    nothing: "Nothing to undo",
    done: (label: string) => `Undid: ${label}`,
    partial: (label: string) => `Couldn't undo all of: ${label}`,
    gone: (label: string) => `Couldn't undo ${label}: the photo is no longer in the album`,
  },
  /** The score card (docs/05-organising.md, "The score card"). */
  card: {
    title: "Photo score",
    starred: "Starred",
    reading: "still reading the photo",
    breakdown: "What made this score",
    total: "Total",
    footer: "Ctrl+Up and Ctrl+Down nudge it by 1. Star +50, hidden −50.",
    notAnalysed: "Focus, exposure and colour are added once the photo has been read.",
    remeasure: "Subject focus, contrast, noise and saturation are added when the next scan reads this photo again.",
  },
};
