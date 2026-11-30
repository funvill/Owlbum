// Text shown by the edit feature (src/features/edit).
// docs/06-editing-and-file-actions.md, "Edit mode", "Before and after" and
// "Rotate and flip outside edit mode".

export const editText = {
  /** Why a photo cannot be edited (docs/06, "Formats"). */
  video: "Videos cannot be edited",
  animated: "Animated pictures cannot be edited",
  /** The info toast after a turn that skipped videos or animated pictures. */
  skipped: (n: number) => `Skipped ${n} that cannot be edited`,

  /** Edit mode (docs/06, "Edit mode"). */
  region: "Edit photo",
  stage: "Photo being edited",
  toolbar: "Edit tools",
  /** The toggle that shows the original beside the edit (issue 265). */
  showOriginal: "Show original",
  showOriginalTooltip: "Show the original beside the edited photo",
  crop: "Crop",
  handles: {
    nw: "Resize from the top left",
    ne: "Resize from the top right",
    sw: "Resize from the bottom left",
    se: "Resize from the bottom right",
    n: "Resize from the top",
    s: "Resize from the bottom",
    w: "Resize from the left",
    e: "Resize from the right",
  },
  aspect: "Aspect ratio",
  aspects: {
    free: "Free",
    original: "Original",
    square: "Square",
    "4:5": "4:5",
    "3:2": "3:2",
    "16:9": "16:9",
  },
  swap: "Swap portrait and landscape",
  swapUnavailable: "Choose Original, 4:5, 3:2 or 16:9 to swap",
  rotateLeft: "Rotate left",
  rotateRight: "Rotate right",
  flip: "Flip horizontally",
  straighten: "Straighten",
  /** The edit panel's sections (issue 252; owner's feedback on 0.2.3, issue 278). */
  cropTurn: "Crop and turn",
  light: "Light",
  colour: "Colour",
  exposure: "Exposure",
  highlights: "Highlights",
  shadows: "Shadows",
  whites: "Whites",
  blacks: "Blacks",
  brightness: "Brightness",
  contrast: "Contrast",
  saturation: "Saturation",
  warmth: "Warmth",
  tint: "Tint",
  /** The mono control: colour, black and white, or sepia. */
  mono: "Colour, black and white or sepia",
  monos: {
    off: "Colour",
    bw: "B&W",
    sepia: "Sepia",
  },
  /** The Levels and curve section (issue 253). */
  levelsCurve: "Levels and curve",
  levels: "Levels",
  blackPoint: "Black point",
  midtones: "Midtones",
  whitePoint: "White point",
  /** A black or white point as a level from 0 to 255. */
  level: (v: number) => String(Math.round(v * 255)),
  /** The midtones handle's value: its gamma, "1.00". */
  gamma: (g: number) => g.toFixed(2),
  resetLevels: "Reset levels",
  curve: "Curve",
  curveHelp:
    "Click the line to add a point and drag to move it. Double-click a point or press Delete to remove it. Left and Right pick a point, Shift with the arrow keys moves it, and Insert adds one.",
  curveStart: "Black end",
  curveEnd: "White end",
  curvePoint: (i: number) => `Point ${i}`,
  /** A curve point's value, as input and output from 0 to 100. */
  curveValue: (x: number, y: number) => `input ${Math.round(x * 100)}, output ${Math.round(y * 100)}`,
  /** The selected point, for screen readers: "Point 1: input 50, output 70". */
  curveSelected: (label: string, x: number, y: number) => `${label}: input ${Math.round(x * 100)}, output ${Math.round(y * 100)}`,
  resetCurve: "Reset curve",
  resetSlider: "Double-click to reset",
  /** A slider's value: "+2.5°", "-3°", "0°"; "+10", "-20", "0". */
  degrees: (v: number) => `${signed(v)}°`,
  amount: (v: number) => signed(v),
  auto: "Auto",
  autoTooltip: "Set light and colour from the photo",
  autoFailed: "Couldn't work out Auto for this photo.",
  before: "Before",
  reset: "Reset",
  cancel: "Cancel",
  done: "Done",
  keepFailed: (reason: string) => `Couldn't keep the edit: ${reason}`,
  /** The question before leaving edit mode with changes (owner's feedback, issue 278). */
  discardAskTitle: "Discard your changes to this photo?",
  discardAskText: "The photo stays as it was when you started editing.",
  discardAskKeep: "Keep editing",
  discardAskDiscard: "Discard",

  /** Saving (docs/06, "Saving" and "The photo menu"). */
  save: (n: number) => (n > 1 ? `Save (${n})` : "Save"),
  saveTooltip: (bin: string) =>
    `Save the edit into the photo file (the original goes to the ${bin})`,
  saveAll: (n: number) => `Save all (${n})`,
  saveAllTooltip: "Save every edit into its photo file",
  /** The question before Save all (owner's feedback, issue 209). */
  saveAllAskTitle: (n: number) => (n === 1 ? "Save the edit into its photo file?" : `Save ${n} edits into their photo files?`),
  saveAllAskText: (bin: string) =>
    `The photo files will be overwritten with the edits. The originals go to the ${bin}.`,
  saveAllAskNever: "Don't ask again, always overwrite",
  saveAllAskYes: "Yes",
  saveAllAskCancel: "Cancel",
  revert: "Revert to original",
  revertTooltip: "Remove the edit and show the photo as it is in the file",
  saving: "Saving…",
  finishingSaving: "Finishing saving…",
  savingProgress: (done: number, total: number) =>
    `Saving ${done + 1} of ${total}…`,
  copyOnly: (label: string) => `${label} photos can only be saved as a copy`,
  beingSaved: "This photo is being saved",
  saved: (n: number) => (n === 1 ? "Saved 1 photo" : `Saved ${n} photos`),
  savedSomeFailed: (saved: number, names: readonly string[]) =>
    `Saved ${saved}, ${names.length} failed: ${names.slice(0, 3).join(", ")}${names.length > 3 ? "…" : ""}`,
  /** Presets (docs/06, "Presets"; issue 255). */
  presets: {
    section: "Presets",
    builtin: {
      warm: "Warm",
      cool: "Cool",
      punchy: "Punchy",
      soft: "Soft",
      vivid: "Vivid",
      matte: "Matte",
      bw: "B&W",
      bw_high: "B&W high contrast",
      sepia: "Sepia",
    } as Record<string, string>,
    apply: (name: string) => `Apply ${name}`,
    save: "Save as preset…",
    saveTitle: "Save as preset",
    renameTitle: "Rename preset",
    name: "Name",
    nameEmpty: "Type a name",
    nameTooLong: (max: number) => `Use at most ${max} characters`,
    exists: (name: string) => `A preset called ${name} already exists. Replace it?`,
    replace: "Replace",
    saveButton: "Save",
    renameButton: "Rename",
    cancel: "Cancel",
    more: (name: string) => `More for ${name}`,
    rename: "Rename…",
    remove: "Delete",
    removed: (name: string) => `Deleted the preset ${name}`,
    failed: (message: string) => `Couldn't save the presets: ${message}`,
    menu: "Apply preset",
    menuTooltip: "Give the photos a preset's light and colour; their crop and turn are kept",
    menuLoading: "Loading the presets…",
  },
  /** Save all leaves out photos it cannot write over (owner's feedback on 0.2.0, issue 236). */
  skippedCopyOnly: (k: number) =>
    k === 1
      ? ". 1 photo can't be saved over its file; use Save as… for it"
      : `. ${k} photos can't be saved over their files; use Save as… for them`,
};

/** A number with its sign: "+2.5", "-3", "0". */
function signed(v: number): string {
  if (v === 0) return "0";
  return v > 0 ? `+${v}` : String(v);
}
