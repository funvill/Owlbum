// Text of the photo menu's Save as… dialog, which saves copies of the
// chosen photos into a folder, and of its progress bar and toast.
// docs/06-editing-and-file-actions.md, "Save copies". Messages Rust writes
// (failures) are in crates/owlbum-core/src/text/files.rs.

import { formatNumber } from "./i18n/locale";

function group(n: number): string {
  return formatNumber(n);
}

export const copiesText = {
  /** The photo menu item, for one photo or many. */
  menuItem: "Save as…",
  menuTooltip: "Save copies in a folder: the originals, smaller, or without their metadata",
  /** The dialog's title. */
  titleOne: (name: string) => `Save a copy of ${name}`,
  titleMany: (n: number) => `Save copies of ${group(n)} photos`,
  folder: "Folder",
  noFolder: "No folder chosen",
  choose: "Choose…",
  chooseFolderFirst: "Choose a folder for the copies",
  what: "What to save",
  original: "Original files, unchanged",
  originalHelp: "Exact copies of the files, videos included.",
  changed: "Changed copies",
  changedHelp: "Videos and animated pictures are skipped.",
  edits: "Apply my edits",
  editsHelp: "Crop, turn and colour changes made in Owlbum",
  resize: "Make them smaller",
  longEdge: "Longest side in pixels",
  limit: "Keep each file under a size",
  maxMb: "Largest file size in MB",
  limitHelp: "Lowers the JPEG quality, then makes the picture smaller, until it fits.",
  format: "Format",
  formatKeep: "Same as the photo where possible",
  formatJpeg: "JPEG",
  quality: "JPEG quality (50 to 100)",
  metadata: "Metadata",
  metadataKeep: "Keep all",
  metadataNoLocation: "Remove location only",
  metadataNone: "Remove all (EXIF, XMP, IPTC)",
  outOfRange: (lo: number, hi: number) => `A whole number from ${group(lo)} to ${group(hi)}`,
  cancel: "Cancel",
  save: "Save",
  /** The bar under the top bar while copies are saved. */
  barRegion: "Saving copies",
  saving: (done: number, total: number) => `Saving copies: ${group(done)} of ${group(total)}`,
  stop: "Cancel",
  /** The toast at the end. */
  saved: (n: number) => (n === 1 ? "Saved 1 copy" : `Saved ${group(n)} copies`),
  skipped: (n: number) => `. Skipped ${group(n)} ${n === 1 ? "video or animated picture" : "videos or animated pictures"}`,
  failed: (n: number, names: string) => `. ${group(n)} failed: ${names}`,
  cancelled: ". Cancelled",
  show: "Show in folder",
};
