// Text shown by the album feature (src/features/album).
// docs/04-browsing.md, "Start screen", "Opening a folder", "Top bar",
// "Album banners", "Reading bar", "Notices" and "Toasts and other dialogs".

import { formatNumber } from "./i18n/locale";

/** "1 photo", "2,140 photos": the plural "s" only when the number is not 1. */
function plural(n: number, one: string, many: string): string {
  return n === 1 ? one : many;
}

/** "2,140": thousands separators. */
function count(n: number): string {
  return formatNumber(n);
}

/** "4.2 MB". */
function megabytes(bytes: number): string {
  return `${(bytes / 1_000_000).toFixed(1)} MB`;
}

export const albumText = {
  // Reading bar
  readingLabel: "Reading photos",
  /** Before reading starts (owner's feedback on 0.1.7, issue 228): a new album's first scan… */
  scanFirst: "Scanning the folder…",
  /** …and a rescan or a pass the watch started. */
  scanRescan: "Rescanning the folder…",
  /** While the walk runs, once files are found (#317). */
  scanWalking: (firstScan: boolean, found: number) =>
    `${firstScan ? "Scanning" : "Rescanning"} the folder… ${count(found)} found`,
  /** The stages after the walk, each with its own count (#317). */
  scanMatching: (n: number, total: number) => `Checking for moved photos ${count(n)} / ${count(total)}`,
  scanListing: (n: number, total: number) => `Reading photo details ${count(n)} / ${count(total)}`,
  scanReading: (done: number, found: number) => `Making thumbnails ${count(done)} / ${count(found)}`,
  scanReadBack: (n: number, total: number) => `Reading info in the files ${count(n)} / ${count(total)}`,
  lessThanAMinute: "less than a minute left",
  minutesLeft: (m: number) => `about ${m} ${plural(m, "minute", "minutes")} left`,
  hoursLeft: (h: number, m: number) =>
    `about ${h} ${plural(h, "hour", "hours")} ${m} ${plural(m, "minute", "minutes")} left`,

  // Start screen
  startHeading: "Open a folder of photos",
  startIntro: "Look through your photos, star the best ones and drag them into other programs. Nothing leaves this computer.",
  openFolder: "Open folder",
  recentHeading: "Recent folders",
  notFound: "Not found — is the drive connected?",
  removeRecent: "Remove from this list",

  // Body
  opening: (name: string) => `Opening ${name}…`,
  noPhotos: "No photos in this folder.",
  dropHere: "Drop to open this folder",
  photosRegion: "Photos",
  /** The reading bar's landmark name. */
  readingRegion: "Reading progress",

  // Review screen splitters (docs/04-browsing.md, "Splitters")
  resizeGrid: "Resize thumbnail column",
  resizeDetails: "Resize details panel",
  resizeStrip: "Resize thumbnail strip",
  /** The panel buttons at the preview's top corners (issues 185, 228). */
  panels: "Panels",
  thumbnails: "Thumbnails",
  /** The thumbnails' three-mode button names the mode it shows now (issue 228). */
  thumbnailsMode: { left: "Thumbnails: left", bottom: "Thumbnails: bottom", hidden: "Thumbnails: hidden" },
  thumbnailsPanels: "Thumbnails panel",
  /** The three-mode button while editing (issue 278). */
  thumbnailsLeaveEdit: "Leave edit mode and show the thumbnails",
  details: "Details panel",
  showThumbnails: "Show thumbnails",
  showDetails: "Show details panel",

  // Top bar
  /** The top bar's button that opens another folder (the Start screen's says Open folder). */
  open: "Open",
  showWholeAlbum: "Show whole album",
  viewOnlyBadge: "View only",
  /** A changing key was pressed in a view-only album. */
  viewOnlyToast: "This album is view-only.",
  tidy: "Tidy…",
  tidyTooltip: "Remove what Owlbum remembers about photos that are no longer in the album",

  // Tidy (docs/05-organising.md, "Tidy")
  tidyTitle: "Tidy album",
  tidyLooking: "Looking…",
  tidyNothing: "Nothing to tidy: every photo Owlbum knows about is still in the album.",
  tidyScanning: "Owlbum is still reading the album. Tidy when it has finished.",
  tidyExplain:
    "These photos are no longer in the album. Removing them deletes their stars, notes, people and tags for good. No photo file is touched.",
  tidyTopFolder: "(top folder)",
  tidyFolderGone: "This whole folder is gone",
  tidyFolderGoneTooltip:
    "If it is on a drive that is not plugged in, plug it in and let Owlbum read the album again before tidying.",
  tidySelected: (n: number, of: number) => `${n} of ${of} selected`,
  tidyRemove: (n: number) => `Remove ${n} ${plural(n, "entry", "entries")}`,
  tidyRemoved: (n: number) => `Removed ${n} ${plural(n, "entry", "entries")}.`,
  tidyRemovedKept: (n: number, kept: number) =>
    `Removed ${n} ${plural(n, "entry", "entries")}. ${kept} ${plural(kept, "photo was", "photos were")} found again and kept.`,
  close: "Close",

  // Banners
  viewOnlyLocked: (host: string) =>
    `View only: this album is open on ${host}. Stars, notes, edits and tagging are off until it is closed there.`,
  viewOnlyReadOnly: "View only: this folder can't be written to. Stars, notes, edits and tagging are off.",
  viewOnlyInMemory: "View only: this folder can't be written to, so nothing Owlbum learns about these photos is kept.",
  viewOnlyNewer: "This album was last used by a newer Owlbum. It is open view-only.",
  viewOnlyDamaged: "View only: this album's database is damaged.",
  viewOnlyChosenHost: (host: string) => `View only: this album may be open on ${host}.`,
  viewOnlyChosen: "View only: you opened this album view-only.",
  conflict: (file: string) =>
    `Another computer changed this album at the same time. Owlbum is using its own copy and has not merged "${file}".`,
  tryAgain: "Try again",
  restoreBackupEllipsis: "Restore backup…",
  openForChanges: "Open for changes",

  // Notices and the Files not shown dialog
  noticesLabel: "Files not shown",
  unsupportedNotice: (n: number, labels: readonly string[]) =>
    `${count(n)} ${plural(n, "file", "files")} not supported yet (${labels.join(", ")})`,
  unreadableNotice: (n: number) => `${count(n)} ${plural(n, "file", "files")} could not be read`,
  noticeSeparator: " · ",
  notShownTitle: "Files not shown",
  notShownLoading: "Reading the list…",
  notShownEmpty: "Every file is shown.",
  copyList: "Copy list",
  listCopied: "Copied the list",

  // Questions when opening. Their sentences are the error's message, from Rust.
  staleTitle: "Is this album open somewhere else?",
  openAnyway: "Open anyway",
  openViewOnly: "Open view-only",
  damagedTitle: "This album's database is damaged",
  restoreBackup: "Restore backup",
  cancel: "Cancel",

  // Toasts
  couldNotOpen: (name: string, message: string) => `Couldn't open ${name}: ${message}`,
  lastFolderMissing: (name: string) => `The last folder isn't available: ${name}`,
  dropAFolder: "Drop a folder to open it.",
  // docs/03-media-and-scanning.md, "When watching cannot be trusted": said once per session.
  readBack: (n: number) => (n === 1 ? "Read info from 1 file" : `Read info from ${n.toLocaleString()} files`),
  notWatching:
    "Owlbum can't watch this folder for changes. It checks when you come back to the window; use Rescan to check now.",
};

/** The tagging bar (docs/07-tagging.md, "The tagging bar"). */
/** The line above an album saying that Owlbum can tag photos (docs/07-tagging.md, "The first-album line"; issue 329). */
export const taggingHintText = {
  text: "Owlbum can tag your photos, describe them and name birds and insects, so you can search for what is in them. It all runs on this computer, and nothing is downloaded until you choose.",
  open: "See photo tagging",
  dismiss: "Don't show this again",
};

export const taggingBarText = {
  label: "Tagging photos",
  progress: (seen: number, total: number) => `Tagging ${count(seen)} of ${count(total)}`,
  /** While a tagger's species list is read, before its first photo (issue 329). */
  preparing: (read: number, total: number) => `Reading the species list: ${count(read)} of ${count(total)} names`,
  /** After the count when the work takes more than one step: the fast jobs first, then the slow ones (issue 329). */
  stepPart: (n: number, of: number) => ` · step ${n} of ${of}`,
  /** After the count while it runs (owner's feedback on 0.1.7, issue 228): " (estimate: 15 min)". */
  estimatePart: (seconds: number) => ` (estimate: ${shortTime(seconds)})`,
  failedPart: (failed: number) => ` · ${count(failed)} failed`,
  pausedPart: " · paused",
  pause: "Pause",
  resume: "Resume",
  /** Before Start tagging (owner's feedback on 0.2.4, issue 299). */
  notStarted: (left: number) => `${count(left)} ${plural(left, "photo is", "photos are")} not tagged yet.`,
  start: "Start tagging",
  dismiss: "Hide the tagging bar until Owlbum starts again",
  stopped: (problem: string) => `Tagging stopped: ${problem}`,
  notWorking: "Tagging is not working: a chosen model is damaged or would not load.",
  settings: "Settings",
  tryAgain: "Try again",
  couldNotTag: (failed: number) => `${count(failed)} ${plural(failed, "photo", "photos")} could not be tagged.`,
  retryFailed: "Try failed photos again",
  hide: "Hide",
  // docs/07-tagging.md, "Downloading the runtime": offered when the library is missing, and only fetched when asked.
  runtimeMissing:
    "Tagging needs ONNX Runtime, Microsoft's library for running the models, and it is not on this computer. Download it (about 6.4 MB on Windows or 11 MB on Linux, from Microsoft's NuGet package)?",
  // The same offer while Local programs keep tagging without it (issue 298).
  runtimeMissingSome:
    "The model taggers need ONNX Runtime, Microsoft's library for running the models, and it is not on this computer; Local programs keep tagging. Download it (about 6.4 MB on Windows or 11 MB on Linux, from Microsoft's NuGet package)?",
  download: "Download",
  downloadingRuntime: "Downloading ONNX Runtime",
  runtimeProgress: (received: number, total: number) =>
    total > 0 ? `Downloading ONNX Runtime: ${megabytes(received)} of ${megabytes(total)}` : "Downloading ONNX Runtime…",
  cancel: "Cancel",
  /**
   * The bar's tooltip and accessible description (owner's feedback,
   * issue 198): what it is and what it is doing now.
   */
  about: {
    describing: (model: string | null) => (model === null ? "describing photos" : `describing photos with ${model}`),
    keywords: (model: string | null) => (model === null ? "finding keywords" : `finding keywords with ${model}`),
    species: (model: string) => `naming species with ${model}`,
    /** "a and b", "a, b and c". */
    list: (parts: string[]) =>
      parts.length > 1 ? `${parts.slice(0, -1).join(", ")} and ${parts[parts.length - 1]}` : (parts[0] ?? ""),
    running: (doing: string, seen: number, total: number) =>
      `Photo tagging: ${doing}, ${count(seen)} of ${count(total)} done`,
    /** One step of several (issue 329): "Photo tagging, step 1 of 2: Tags and Water, 120 of 2,000 photos done". */
    step: (n: number, of: number) => (of > 1 ? `Photo tagging, step ${n} of ${of}: ` : "Photo tagging: "),
    stepPhotos: (jobs: string, seen: number, total: number) => `${jobs}, ${count(seen)} of ${count(total)} photos done`,
    preparing: (job: string, read: number, total: number) =>
      `reading the species list for ${job}, ${count(read)} of ${count(total)} names. This is done once, after the other jobs`,
    leftInStep: (seconds: number) => `, ${timeLeft(seconds)} left in this step`,
    tagging: "tagging photos on this computer",
    failed: (failed: number) => `, ${count(failed)} failed`,
    left: (seconds: number) => `, ${timeLeft(seconds)} left`,
    notStarted: (left: number) =>
      `Photo tagging has not started: ${count(left)} ${plural(left, "photo is", "photos are")} not tagged yet. Start tagging to tag them.`,
    waiting: (seen: number, total: number) =>
      `Photo tagging will start when the folder has been read: ${count(seen)} of ${count(total)} done.`,
    paused: (seen: number, total: number) =>
      `Photo tagging is paused: ${count(seen)} of ${count(total)} done. Resume to go on.`,
    stopped: (problem: string) => `Photo tagging stopped by itself: ${problem}`,
    runtimeMissing: "Photo tagging cannot start: ONNX Runtime is not on this computer. Download offers to fetch it.",
    runtimeMissingSome:
      "Photo tagging goes on with the Local programs only: ONNX Runtime, which the model taggers need, is not on this computer. Download offers to fetch it.",
    notWorking: "Photo tagging is not working: a chosen model is damaged or would not load. Settings has the models.",
    finished: (failed: number) =>
      `Photo tagging has finished. ${count(failed)} ${plural(failed, "photo", "photos")} could not be tagged.`,
  },
};

/** "15 min", "1 h 40 min", "under 1 min": the tagging bar's estimate, and the one in Settings. */
export function shortTime(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  if (minutes < 1) return "under 1 min";
  if (minutes < 60) return `${minutes} min`;
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return m === 0 ? `${h} h` : `${h} h ${m} min`;
}

/** "about 15 minutes", "about 2 hours", "less than a minute". */
function timeLeft(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  if (minutes < 1) return "less than a minute";
  if (minutes < 90) return `about ${minutes} ${plural(minutes, "minute", "minutes")}`;
  const hours = Math.round(minutes / 60);
  return `about ${hours} ${plural(hours, "hour", "hours")}`;
}
