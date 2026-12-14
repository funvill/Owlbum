// Text shown by the preview feature (src/features/preview).
// docs/04-browsing.md, "Preview pane".

export const previewText = {
  showBoxes: "Show boxes",
  hideBoxes: "Hide boxes",
  withoutBoxes: (label: string) => `${label}. This photo has none yet.`,
  boxCard: (label: string) => `Box: ${label}`,
  foundBy: (tagger: string, score: number | null) =>
    score === null ? `Found by ${tagger}` : `Found by ${tagger}, score ${score}%`,
  drawnBox: "You drew or changed this box",
  faceFromFile: "Named in the photo's file",
  namedByYou: "Named by you",
  unnamedFace: "Face with no name",
  whoIsThis: "Who is this?",
  faceNameRequired: "Type a name first.",
  saveName: "Save name",
  renameFace: "Change the name",
  unnameFace: (name: string) => `This is not ${name}: take the name away`,
  notAFace: "Not a face: take this box away",
  correct: "Correct",
  wrong: "Wrong: take this box away",
  lookAgain: "Look at this photo again",
  drawBox: "Draw box",
  moveBox: "Move box",
  renameBox: "Rename box",
  removeBox: "Remove box",
  cancelBox: "Cancel",
  drawBoxHint: "Drag over the object to draw a box.",
  moveBoxHint: "Drag to move the box.",
  saveBox: "Save box",
  boxNameRequired: "Enter an object name.",
  boxName: "Object name",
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
