import type { BuiltinPreset } from "../bindings/BuiltinPreset";
import type { EditCommands } from "../bindings/edit";
import type { EditPlan } from "../bindings/EditPlan";
import type { PhotoEdit } from "../bindings/PhotoEdit";
import type { AreaHandlers } from "./types";

/**
 * A plan for page tests: the whole `w × h` picture turned by `rotate`
 * (no straighten, crop or colour). `changes` replaces any field. The real
 * plan comes from Rust; the page never works one out.
 */
export function fakePlan(w = 4032, h = 3024, rotate = 0, changes: Partial<EditPlan> = {}): EditPlan {
  const turned = rotate === 90 || rotate === 270;
  const out = turned ? { w: h, h: w } : { w, h };
  return {
    key: `fake${rotate}`,
    pic: { w, h },
    flip: false,
    angle: rotate,
    frame: out,
    crop: { left: 0, top: 0, width: out.w, height: out.h },
    out,
    colour: null,
    tone: null,
    ...changes,
  };
}

/** The edit that changes nothing. */
export const FAKE_IDENTITY: PhotoEdit = {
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

/** Two built-in presets for page tests; Rust has nine (issue 255). */
export const FAKE_PRESETS: BuiltinPreset[] = [
  { id: "warm", colour: { ...FAKE_IDENTITY.colour, warmth: 40, saturation: 10 }, tone: FAKE_IDENTITY.tone },
  { id: "bw", colour: { ...FAKE_IDENTITY.colour, contrast: 15, mono: "bw" }, tone: FAKE_IDENTITY.tone },
];

/**
 * The fake backend's `edit_` commands: plans of a 4032 × 3024 photo; every
 * change succeeds and changes every photo sent.
 */
export const editHandlers: AreaHandlers<EditCommands> = {
  edit_plan: ({ edit }) => fakePlan(4032, 3024, edit.rotate),
  edit_transform: ({ edit, op }) => {
    if (op === "flip") return { ...edit, flip: !edit.flip, rotate: (360 - edit.rotate) % 360 };
    return { ...edit, rotate: (edit.rotate + (op === "rotate_right" ? 90 : 270)) % 360 };
  },
  edit_auto: () => ({
    colour: { brightness: 0, contrast: 0, saturation: 0, warmth: -5, tint: 3, mono: "off" },
    tone: {
      exposure: 12,
      highlights: 0,
      shadows: 8,
      whites: 10,
      blacks: -6,
      levels: { black: 0, white: 1, gamma: 1 },
      curve: [],
    },
  }),
  edit_set: ({ edit }) => ({ changed: true, plan: edit === null ? null : fakePlan(4032, 3024, edit.rotate), revision: 2 }),
  edit_turn: ({ photo_ids }) => ({ changed: photo_ids, skipped: 0, revision: 2 }),
  edit_presets: () => structuredClone(FAKE_PRESETS),
  edit_preset_plans: ({ looks }) => looks.map((_, i) => fakePlan(4032, 3024, 0, { key: `fakepreset${i}` })),
  edit_apply_preset: ({ photo_ids }) => ({ changed: photo_ids, skipped: 0, revision: 2 }),
  edit_revert: ({ photo_ids }) => ({ changed: photo_ids, revision: 2 }),
  edit_status: () => ({ edited: 0, copy_only: 0, waiting: 0, saving: 0 }),
  edit_save_to_file: ({ photo_ids }) => ({ saved: photo_ids, failed: [], skipped: 0, warnings: [], revision: 2 }),
  edit_save_all: () => ({ saved: [], failed: [], skipped: 0, warnings: [], revision: 2 }),
};
