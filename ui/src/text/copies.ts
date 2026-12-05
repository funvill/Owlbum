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
  menuTooltip: "Save copies in a folder: the originals, smaller, in another format, or without their metadata",
  /** The dialog's title. */
  titleOne: (name: string) => `Save a copy of ${name}`,
  titleMany: (n: number) => `Save copies of ${group(n)} photos`,
  /** The sections, each with a heading and a line under it (issue 279). */
  where: "Where",
  noFolder: "No folder chosen",
  choose: "Choose…",
  chooseFolderFirst: "Choose a folder for the copies",
  what: "What to save",
  original: "Original files, unchanged",
  originalHelp: "Exact copies of the files, videos included.",
  changed: "Changed copies",
  changedHelp: "Made by the choices below. Videos and animated pictures are skipped.",
  edits: "Apply my edits",
  editsHelp: "Crop, turn and colour changes made in Owlbum",
  /** Why a section is greyed out while Original files is chosen. */
  onlyChanged: "Original files are copied exactly. Choose Changed copies to change them.",
  size: "Size",
  sizeFull: "Full size, no file size limit",
  resize: "Make them smaller",
  resizeHelp: "A picture that is already smaller is never enlarged.",
  longEdge: "Longest side in pixels",
  limit: "Keep each file under a size",
  maxMb: "Largest file size in MB",
  /** How a size limit is met, by the format chosen. */
  limitHelp: {
    keep: "A JPEG copy loses quality first; any copy is then made smaller, until it fits.",
    jpeg: "Lowers the JPEG quality, then makes the picture smaller, until it fits.",
    png: "Makes the picture smaller until it fits.",
    webp: "Makes the picture smaller until it fits.",
    tiff: "Makes the picture smaller until it fits.",
  },
  formatSection: "Format and quality",
  format: "Format",
  /** The Format choices and the line under the list for each. */
  formats: { keep: "Same as the photo", jpeg: "JPEG", png: "PNG", webp: "WebP (lossless)", tiff: "TIFF (16-bit)" },
  formatHelp: {
    keep: "JPEG, PNG and WebP stay as they are. RAW and JPEG XL become JPEG; TIFF, BMP and GIF become PNG.",
    jpeg: "The smallest files. Transparency becomes white.",
    png: "Lossless. Keeps transparency, and 16-bit colour unless the picture is made smaller.",
    webp: "Lossless. Keeps transparency. Files can be larger than JPEG.",
    tiff: "Lossless, 16 bits a channel, large files. RAW photos are developed from the sensor data, so colours can differ from the preview. Photos with 8-bit colour gain no detail.",
  },
  formatMakesChanged: "Choosing a format saves changed copies.",
  quality: "JPEG quality",
  qualityHelp: "50 to 100. Used for the copies saved as JPEG.",
  metadata: "Metadata from the file",
  metadataKeep: "Keep all",
  metadataNoLocation: "Remove location only",
  metadataNone: "Remove all (EXIF, XMP, IPTC)",
  metadataHelp: "The colour profile is always kept.",
  /** What the album knows about each photo, written so other programs can read it. */
  album: "Info from the album",
  albumHelp: "Written into each copy as XMP, which other photo programs read.",
  albumHelpOriginal: "An exact copy cannot hold it. A file beside each copy can.",
  albumParts: {
    typed: "Title, notes, star and your fields",
    place: "Place",
    people: "People",
    keywords: "Keywords and species",
    description: "Description text",
  },
  albumNoPlace: "Left out: the location is removed.",
  sidecar: "Also write a .xmp file beside each copy",
  sidecarHelp: "Named after the copy, such as IMG_1234.jpg.xmp. Only for photos that have info.",
  outOfRange: (lo: number, hi: number) => `A whole number from ${group(lo)} to ${group(hi)}`,
  /** Save's tooltip while a number is wrong: the field, then what it needs. */
  fieldOutOfRange: (field: string, lo: number, hi: number) =>
    `${field}: a whole number from ${group(lo)} to ${group(hi)}`,
  /** The line above the buttons: what Save will write. */
  summaryOriginal: (n: number) => (n === 1 ? "1 exact copy" : `${group(n)} exact copies, videos included`),
  summaryChanged: (n: number, format: string, parts: string[]) =>
    [`${n === 1 ? "1 photo" : `${group(n)} photos`} → ${format}`, ...parts].join(", "),
  summaryOwnFormat: "their own format",
  summaryLongEdge: (px: number) => `longest side ${group(px)} px`,
  summaryUnder: (mb: number) => `under ${group(mb)} MB`,
  summaryNoEdits: "without edits",
  summaryNoLocation: "location removed",
  summaryNoMetadata: "metadata removed",
  summaryAlbumInfo: "with album info",
  summaryNoAlbumInfo: "without album info",
  summarySidecars: ".xmp files beside them",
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
