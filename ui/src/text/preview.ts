// Text shown by the preview feature (src/features/preview).
// docs/04-browsing.md, "Preview pane".

export const previewText = {
  boxes: "Boxes",
  drawBox: "Draw box",
  moveBox: "Move box",
  renameBox: "Rename box",
  removeBox: "Remove box",
  cancelBox: "Cancel",
  drawBoxHint: "Drag over the object to draw a box.",
  moveBoxHint: "Drag to move the selected box.",
  saveBox: "Save box",
  boxNameRequired: "Enter an object name.",
  boxName: "Object name",
  noBoxes: "No boxes for this photo. Regenerate older object results to get boxes.",
  region: "Preview",
  hint: "Select a photo to see it here.",
  selected: (n: number) => `${n} selected ·`,
  starred: "Starred",
  hidden: "Hidden",
  inStack: (place: number, size: number) => `${place} of ${size} in stack`,
  editedAlbum: "Edited",
  editedFile: "Edited · not saved",
  miniMap: "Where the view is in the photo",
  /** Before/after: the caption over the unedited picture (docs/06). */
  original: "Original",
  /** The caption's edit actions (docs/06-editing-and-file-actions.md, "Edit mode"). */
  edit: "Edit",
  editShortcut: "E",
  before: "Before",
  beforeTooltip: "Hold to see the original (\\)",
  play: "Play video",
  cannotPlay: "This video can't be played on this computer.",
  showInFolder: "Show in folder",
  // docs/04-browsing.md, "Video frames" (issue 226).
  frames: "Frames of the video",
  goTo: (time: string) => `Go to ${time}`,
  saveFrame: "Save frame as photo",
  frameSaved: (name: string) => `Saved the frame as ${name}. It appears in the album in a moment.`,
};

/** "0:07", "1:02:03": a time in a video. */
export function videoTime(ms: number): string {
  const s = Math.floor(Math.max(0, ms) / 1000);
  const h = Math.floor(s / 3600);
  const m = Math.floor(s / 60) % 60;
  const ss = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}
