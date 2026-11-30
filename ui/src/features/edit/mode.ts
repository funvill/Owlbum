// Edit mode (docs/06-editing-and-file-actions.md, "Edit mode").
//
// One photo is edited at a time, inside the preview pane. The draft lives
// here, in the page, until Done stores it with `edit_set`. Rust owns every
// number that turns the draft into pixels: the stage draws the whole-frame
// plan `edit_plan` answers, the quarter turns and the flip are
// `edit_transform`, and Auto is `edit_auto`. The page owns only the crop
// box's geometry (./crop.ts), the slider positions and the aspect choice.

import { create } from "zustand";
import { api, toAppError } from "../../api";
import type { AutoLight } from "../../api/bindings/AutoLight";
import type { Colour } from "../../api/bindings/Colour";
import type { CropRect } from "../../api/bindings/CropRect";
import type { EditPlan } from "../../api/bindings/EditPlan";
import type { Levels } from "../../api/bindings/Levels";
import type { Mono } from "../../api/bindings/Mono";
import type { PhotoEdit } from "../../api/bindings/PhotoEdit";
import type { Row } from "../../api/bindings/Row";
import type { Tone } from "../../api/bindings/Tone";
import type { TurnOp } from "../../api/bindings/TurnOp";
import { showToast } from "../../controls/toastQueue";
import { setEditing } from "../../keys";
import { editText as t } from "../../text/edit";
import { BLOCK, gridBlocks, useGridStore } from "../grid";
import { canChange } from "../organise";
import { aspectRatio, canSwap, fitCropToAspect, turnsWithPhoto, type Aspect } from "./crop";
import { releaseBefore } from "./before";
import { beingSaved } from "./save";

/** The edit that changes nothing. */
export const IDENTITY: PhotoEdit = {
  rotate: 0,
  flip: false,
  straighten: 0,
  crop: { x: 0, y: 0, w: 1, h: 1 },
  colour: { brightness: 0, contrast: 0, saturation: 0, warmth: 0, tint: 0, mono: "off" },
  tone: {
    exposure: 0,
    highlights: 0,
    shadows: 0,
    whites: 0,
    blacks: 0,
    levels: { black: 0, white: 1, gamma: 1 },
    curve: [],
  },
};

/** The colour step's sliders. */
export type ColourSlider = "brightness" | "contrast" | "saturation" | "warmth" | "tint";

/** The tone step's sliders (the levels and the curve have their own controls). */
export type ToneSlider = Exclude<keyof Tone, "levels" | "curve">;

export interface EditModeState {
  /** The photo being edited; null while edit mode is closed. */
  photoId: number | null;
  /** The thumbnail key of that photo, for the stage's picture. */
  thumbKey: string;
  draft: PhotoEdit;
  aspect: Aspect;
  swapped: boolean;
  /** The draft's whole-frame plan (the crop ignored); null until the first answer. */
  plan: EditPlan | null;
  /** Show original (issue 265): the stage shows the original beside the edit, until turned off or edit mode ends. */
  compare: boolean;
  /** The edit as it was when edit mode opened, to tell whether the draft has changes (issue 278). */
  opened: PhotoEdit;
  /** Whether "Discard your changes to this photo?" is open (issue 278). */
  asking: boolean;
}

const closed: EditModeState = {
  photoId: null,
  thumbKey: "",
  draft: IDENTITY,
  aspect: "free",
  swapped: false,
  plan: null,
  compare: false,
  opened: IDENTITY,
  asking: false,
};

export const useEditStore = create<EditModeState>(() => closed);

/** The row of photo `id` among the rows the grid holds. */
export function heldRow(id: number): Row | undefined {
  const blocks = gridBlocks();
  for (const b of blocks.held()) {
    for (let i = b * BLOCK; i < (b + 1) * BLOCK; i++) {
      const row = blocks.row(i);
      if (row?.id === id) return row;
    }
  }
  return undefined;
}

/** Why `row` cannot be edited (docs/06, "Formats"); null when it can. */
export function notEditable(row: Pick<Row, "kind" | "duration_ms">): string | null {
  if (row.kind === "video") return t.video;
  return row.duration_ms !== null ? t.animated : null;
}

/** Within this, two numbers of an edit are the same (docs/06, "Identity and equality"). */
const TOLERANCE = 1e-4;

/** Every number of an edit, in one order. */
function editNumbers(e: PhotoEdit): number[] {
  const { colour: c, tone: n } = e;
  return [
    e.straighten,
    e.crop.x,
    e.crop.y,
    e.crop.w,
    e.crop.h,
    c.brightness,
    c.contrast,
    c.saturation,
    c.warmth,
    c.tint,
    n.exposure,
    n.highlights,
    n.shadows,
    n.whites,
    n.blacks,
    n.levels.black,
    n.levels.white,
    n.levels.gamma,
    ...n.curve.flat(),
  ];
}

/**
 * Whether two edits are the same, as Rust's `same_edit` (docs/06, "Identity
 * and equality"): the quarter turns, the flip, mono and the number of curve
 * points are equal and every number is within 1e-4.
 */
export function sameEdit(a: PhotoEdit, b: PhotoEdit): boolean {
  if (a.rotate !== b.rotate || a.flip !== b.flip || a.colour.mono !== b.colour.mono) return false;
  if (a.tone.curve.length !== b.tone.curve.length) return false;
  const x = editNumbers(a);
  const y = editNumbers(b);
  return x.every((v, i) => Math.abs(v - (y[i] ?? Infinity)) <= TOLERANCE);
}

/** Whether the draft differs from the edit as it was when edit mode opened. */
export const isDirty = (s: EditModeState): boolean => s.photoId !== null && !sameEdit(s.draft, s.opened);

/** Whether edit mode is open (on any photo). */
export const isEditing = () => useEditStore.getState().photoId !== null;

let unfollow: (() => void) | null = null;
/** What to do once the user answered Discard (issue 278). */
let afterLeave: (() => void) | null = null;

function close(): void {
  afterLeave = null;
  unfollow?.();
  unfollow = null;
  setEditing(false);
  releaseBefore();
  useEditStore.setState(closed, true);
}

/**
 * Opens edit mode on photo `id`, which must be the current photo. Another
 * photo's edit mode ends as Done first. Does nothing in a view-only album,
 * for a photo that cannot be edited, or when the photo stops being current
 * before its stored edit arrives, or while a save covers it.
 */
export async function openEdit(id: number): Promise<void> {
  if (!canChange()) return;
  const open = useEditStore.getState().photoId;
  if (open === id) return;
  if (open !== null && !(await finishEdit("done"))) return;
  const row = heldRow(id);
  if (row === undefined || notEditable(row) !== null || beingSaved(row) !== null) return;
  if (useGridStore.getState().current?.id !== id) return;
  let stored: PhotoEdit | null;
  try {
    stored = (await api().invoke("photo_detail", { id })).edit;
  } catch (e) {
    showToast({ kind: "error", message: toAppError(e).message });
    return;
  }
  if (useGridStore.getState().current?.id !== id || isEditing()) return;
  setEditing(true);
  const edit = stored ?? IDENTITY;
  useEditStore.setState({ ...closed, photoId: id, thumbKey: row.thumb_key, draft: edit, opened: edit }, true);
  // Selecting another photo, or the photo leaving the result, ends edit mode as Done.
  unfollow = useGridStore.subscribe((g) => {
    if (g.current?.id !== id) void finishEdit("done", { leaving: true });
  });
  void askPlan();
}

let finishing: Promise<boolean> | null = null;

/**
 * Ends edit mode. Cancel keeps the stored edit as it was. Done stores the
 * draft with `edit_set`; on failure a toast says why and edit mode stays
 * open, unless it is ending because the photo is no longer shown
 * (`leaving`), when it closes anyway. Answers whether it closed.
 */
export function finishEdit(how: "done" | "cancel", { leaving = false } = {}): Promise<boolean> {
  const { photoId, draft } = useEditStore.getState();
  if (photoId === null) return Promise.resolve(true);
  if (how === "cancel") {
    close();
    return Promise.resolve(true);
  }
  if (finishing !== null) return finishing;
  const job = (async () => {
    try {
      await api().invoke("edit_set", { photo_id: photoId, edit: draft });
      if (useEditStore.getState().photoId === photoId) close();
      return true;
    } catch (e) {
      showToast({ kind: "error", message: t.keepFailed(toAppError(e).message) });
      if (leaving && useEditStore.getState().photoId === photoId) close();
      return leaving;
    } finally {
      finishing = null;
    }
  })();
  finishing = job;
  return job;
}

/**
 * Leaving edit mode by Esc, Cancel or the thumbnails' button (owner's
 * feedback, issue 278; docs/06, "Ending edit mode"). With no changes since
 * edit mode opened it ends at once and `then` runs. With changes it asks
 * "Discard your changes to this photo?" first: Discard ends it as Cancel
 * and runs `then`; Keep editing leaves everything as it was.
 */
export function leaveEdit(then?: () => void): void {
  const s = useEditStore.getState();
  if (s.photoId === null) {
    then?.();
    return;
  }
  if (!isDirty(s)) {
    void finishEdit("cancel");
    then?.();
    return;
  }
  afterLeave = then ?? null;
  useEditStore.setState({ asking: true });
}

/** The question's Discard: edit mode ends without the changes. */
export function discardChanges(): void {
  const then = afterLeave;
  void finishEdit("cancel");
  then?.();
}

/** The question's Keep editing (or Esc): edit mode stays as it was. */
export function keepEditing(): void {
  afterLeave = null;
  useEditStore.setState({ asking: false });
}

// Plans: at most one call in flight; a change meanwhile asks again for the newest draft.
let asking = false;
let again = false;

async function askPlan(): Promise<void> {
  if (asking) {
    again = true;
    return;
  }
  asking = true;
  try {
    do {
      again = false;
      const { photoId, draft } = useEditStore.getState();
      if (photoId === null) return;
      try {
        const plan = await api().invoke("edit_plan", { photo_id: photoId, edit: draft, whole: true });
        if (useEditStore.getState().photoId === photoId) useEditStore.setState({ plan });
      } catch {
        // The stage keeps the last plan; the next change asks again.
      }
    } while (again);
  } finally {
    asking = false;
  }
}

/** Turns Show original on or off (docs/06, "Before and after"). */
export function toggleCompare(): void {
  const s = useEditStore.getState();
  if (s.photoId !== null) useEditStore.setState({ compare: !s.compare });
}

/** For tests: nothing open, nothing in flight. */
export function resetEditMode(): void {
  close();
  asking = false;
  again = false;
  finishing = null;
  chain = Promise.resolve();
}

/** Changes the draft; a change to the turn, flip, straighten or colour asks for a new plan. */
function change(next: Partial<PhotoEdit>, extra: Partial<EditModeState> = {}): void {
  const s = useEditStore.getState();
  if (s.photoId === null) return;
  useEditStore.setState({ draft: { ...s.draft, ...next }, ...extra });
  if (Object.keys(next).some((k) => k !== "crop")) void askPlan();
}

/** Button presses go one after another, so each turns the draft the last one made. */
let chain: Promise<unknown> = Promise.resolve();

/** Rotate left, rotate right or flip the draft (`edit_transform`). A 4:5, 3:2 or 16:9 box turns with the photo. */
export function transformDraft(op: TurnOp): Promise<void> {
  const job = async () => {
    const { photoId, draft, aspect, swapped } = useEditStore.getState();
    if (photoId === null) return;
    try {
      const next = await api().invoke("edit_transform", { edit: draft, op });
      if (useEditStore.getState().photoId !== photoId) return;
      const turned = op !== "flip" && turnsWithPhoto(aspect);
      change(next, turned ? { swapped: !swapped } : {});
    } catch (e) {
      showToast({ kind: "error", message: toAppError(e).message });
    }
  };
  const next = chain.then(job, job);
  chain = next.catch(() => {});
  return next;
}

export function setStraighten(straighten: number): void {
  change({ straighten });
}

export function setColour(field: ColourSlider, value: number): void {
  change({ colour: { ...useEditStore.getState().draft.colour, [field]: value } });
}

export function setTone(field: ToneSlider, value: number): void {
  change({ tone: { ...useEditStore.getState().draft.tone, [field]: value } });
}

/** The levels: black point, white point and gamma (issue 253). */
export function setLevels(levels: Levels): void {
  change({ tone: { ...useEditStore.getState().draft.tone, levels } });
}

/** The tone curve's points, as the editor holds them; Rust clamps and smooths (issue 253). */
export function setCurve(curve: [number, number][]): void {
  change({ tone: { ...useEditStore.getState().draft.tone, curve } });
}

/** A preset's colour and tone, replacing the draft's; the geometry is kept (issue 255). */
export function setLook(colour: Colour, tone: Tone): void {
  change({ colour, tone });
}

/** Colour, black and white, or sepia. */
export function setMono(mono: Mono): void {
  change({ colour: { ...useEditStore.getState().draft.colour, mono } });
}

export function setCrop(crop: CropRect): void {
  change({ crop });
}

/** Chooses an aspect preset and refits the crop; the active one again changes nothing. */
export function chooseAspect(aspect: Aspect): void {
  const s = useEditStore.getState();
  if (s.photoId === null || s.plan === null || s.aspect === aspect) return;
  refit(aspect, false);
}

/** Swaps portrait and landscape, where the preset allows it, and refits. */
export function swapAspect(): void {
  const s = useEditStore.getState();
  if (s.photoId === null || s.plan === null || !canSwap(s.aspect, s.plan.frame)) return;
  refit(s.aspect, !s.swapped);
}

function refit(aspect: Aspect, swapped: boolean): void {
  const { plan, draft } = useEditStore.getState();
  if (plan === null) return;
  const ratio = aspectRatio(aspect, swapped, plan.frame);
  const crop = ratio === null ? draft.crop : fitCropToAspect(draft.crop, ratio, plan.frame);
  change({ crop }, { aspect, swapped });
}

/** The draft back to identity, Free, not swapped. */
export function resetDraft(): void {
  change({ ...IDENTITY }, { aspect: "free", swapped: false });
}

/**
 * Auto: every light and colour field from `edit_auto` except mono and the
 * curve (issue 254); the geometry, mono and the curve of the draft are kept.
 */
export async function autoColour(): Promise<void> {
  const id = useEditStore.getState().photoId;
  if (id === null) return;
  try {
    const auto: AutoLight = await api().invoke("edit_auto", { photo_id: id });
    if (useEditStore.getState().photoId !== id) return;
    const { colour, tone } = useEditStore.getState().draft;
    change({
      colour: { ...auto.colour, mono: colour.mono },
      tone: { ...auto.tone, curve: tone.curve },
    });
  } catch {
    showToast({ kind: "error", message: t.autoFailed });
  }
}
