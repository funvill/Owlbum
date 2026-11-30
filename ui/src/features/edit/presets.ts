// Edit presets (docs/06-editing-and-file-actions.md, "Presets"; issue 255):
// a named colour and tone, never geometry. Rust holds the built-in list
// (`edit_presets`); the owner's own presets are the `edit.presets` setting,
// so they work in every album. Edit mode's Presets section sets the draft's
// colour and tone; the photo menu's Apply preset gives them to every
// target with `edit_apply_preset`, one undo step.

import { useEffect } from "react";
import { create } from "zustand";
import { api, toAppError } from "../../api";
import type { BuiltinPreset } from "../../api/bindings/BuiltinPreset";
import type { EditPreset } from "../../api/bindings/EditPreset";
import type { LookInput } from "../../api/bindings/LookInput";
import { showToast } from "../../controls/toastQueue";
import { editText } from "../../text/edit";
import { useSettingsStore } from "../app/settings";
import { canChange } from "../organise";

const t = editText.presets;

/** The longest name, as Rust's `NAME_MAX`. */
export const NAME_MAX = 60;

/** A preset as the page lists it: built-in ones first, then the owner's. */
export interface Preset {
  /** Unique in the list: `builtin:<id>` or `own:<name>`. */
  key: string;
  name: string;
  own: boolean;
  look: LookInput;
}

export const usePresetStore = create<{ builtin: BuiltinPreset[] | null }>(() => ({ builtin: null }));

let loading: Promise<void> | null = null;

/** Asks Rust for the built-in presets once; a failure asks again next time. */
export function loadPresets(): Promise<void> {
  if (usePresetStore.getState().builtin !== null) return Promise.resolve();
  loading ??= api()
    .invoke("edit_presets")
    .then(
      (builtin) => usePresetStore.setState({ builtin }),
      () => {},
    )
    .finally(() => {
      loading = null;
    });
  return loading;
}

/** For tests: nothing loaded. */
export function resetPresets(): void {
  usePresetStore.setState({ builtin: null });
  loading = null;
}

/** A built-in preset's name, from the page's strings. */
export const builtinName = (id: string) => t.builtin[id] ?? id;

const EMPTY: EditPreset[] = [];

/** The owner's presets, from the settings. */
export const useOwnPresets = () => useSettingsStore((s) => s.settings?.["edit.presets"] ?? EMPTY);

/** Every preset, built-in ones first; null until the built-in list arrives. */
export function presetList(builtin: BuiltinPreset[] | null, own: EditPreset[]): Preset[] | null {
  if (builtin === null) return null;
  return [
    ...builtin.map((p) => ({ key: `builtin:${p.id}`, name: builtinName(p.id), own: false, look: { colour: p.colour, tone: p.tone } })),
    ...own.map((p) => ({ key: `own:${p.name}`, name: p.name, own: true, look: { colour: p.colour, tone: p.tone } })),
  ];
}

/** The list, kept current, for components; loads the built-in ones. */
export function usePresets(): Preset[] | null {
  const builtin = usePresetStore((s) => s.builtin);
  const own = useOwnPresets();
  useEffect(() => {
    if (builtin === null) void loadPresets();
  }, [builtin]);
  return presetList(builtin, own);
}

/** Names match ignoring case and the spaces round them. */
const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

/** The owner's preset called `name`, if there is one. */
export function ownPreset(name: string): EditPreset | undefined {
  return (useSettingsStore.getState().settings?.["edit.presets"] ?? []).find((p) => same(p.name, name));
}

/** Why `name` cannot be used, or null. */
export function nameProblem(name: string): string | null {
  const n = name.trim();
  if (n === "") return t.nameEmpty;
  if ([...n].length > NAME_MAX) return t.nameTooLong(NAME_MAX);
  return null;
}

async function writeOwn(list: EditPreset[]): Promise<boolean> {
  const settings = useSettingsStore.getState();
  await settings.update({ "edit.presets": list });
  const error = useSettingsStore.getState().error;
  if (error !== null) {
    showToast({ kind: "error", message: t.failed(error.message) });
    return false;
  }
  return true;
}

const own = () => useSettingsStore.getState().settings?.["edit.presets"] ?? [];

/**
 * Saves `look` as the owner's preset `name`. A preset with that name
 * already is replaced in its place; else the new one goes last.
 */
export function saveOwnPreset(name: string, look: LookInput): Promise<boolean> {
  const preset: EditPreset = { name: name.trim(), colour: look.colour, tone: look.tone };
  const list = own();
  const at = list.findIndex((p) => same(p.name, name));
  return writeOwn(at < 0 ? [...list, preset] : list.map((p, i) => (i === at ? preset : p)));
}

/** Renames the owner's preset `from` to `to`; another preset called `to` is replaced. */
export function renameOwnPreset(from: string, to: string): Promise<boolean> {
  const list = own();
  const moved = list.find((p) => p.name === from);
  if (moved === undefined) return Promise.resolve(false);
  const renamed = { ...moved, name: to.trim() };
  return writeOwn(list.filter((p) => p === moved || !same(p.name, to)).map((p) => (p === moved ? renamed : p)));
}

/** Deletes the owner's preset `name`. */
export async function deleteOwnPreset(name: string): Promise<void> {
  if (await writeOwn(own().filter((p) => p.name !== name))) showToast({ kind: "info", message: t.removed(name) });
}

/**
 * The photo menu's Apply preset: gives every photo in `ids` the preset's
 * colour and tone, keeping each one's geometry, as one undo step. Videos
 * and animated pictures are skipped, with an info toast.
 */
export async function applyPreset(ids: number[], look: LookInput): Promise<void> {
  if (!canChange() || ids.length === 0) return;
  try {
    const reply = await api().invoke("edit_apply_preset", { photo_ids: ids, look });
    if (reply.skipped > 0) showToast({ kind: "info", message: editText.skipped(reply.skipped) });
  } catch (e) {
    showToast({ kind: "error", message: toAppError(e).message });
  }
}
