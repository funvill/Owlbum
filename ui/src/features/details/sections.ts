// The details panel's foldable sections (docs/04-browsing.md, "Sections").
// Which are folded is the setting `sections`, `{ [id]: boolean }`; a
// missing id counts as open. Their order is the setting `sections.order`,
// a list of ids the owner sets by dragging a header (owner's feedback on
// 0.2.2, issue 266). Each tagger with something to show has a section of
// its own, `tagger:{id}` (issue 285); one the order does not hold yet goes
// at the end.

import { useCallback, useMemo, useState } from "react";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import { detailsText, type FixedSectionId, type SectionId } from "../../text/details";
import { useSettingsStore } from "../app";

/**
 * Every section, in the default order. Rust keeps the same list
 * (`SECTION_IDS` in `appdata/settings.rs`; a test there reads this one).
 */
export const SECTION_IDS: readonly FixedSectionId[] = [
  "photo",
  "camera",
  "histogram",
  "place",
  "people",
  "notes",
  "exif",
];

/** The prefix of a tagger's section id. */
const TAGGER = "tagger:";

/** The section id of a tagger. */
export const taggerSection = (id: string): SectionId => `${TAGGER}${id}`;

/** The tagger a section id names, or null for a fixed section. */
export function sectionTagger(id: SectionId): string | null {
  return id.startsWith(TAGGER) ? id.slice(TAGGER.length) : null;
}

function isFixed(id: string): id is FixedSectionId {
  return (SECTION_IDS as readonly string[]).includes(id);
}

/** A tagger section id as Rust keeps it: `tagger:` and 1 to 64 letters, digits, `-` and `_`. */
const TAGGER_ID = /^tagger:[A-Za-z0-9_-]{1,64}$/;

function isSectionId(id: string): id is SectionId {
  return isFixed(id) || TAGGER_ID.test(id);
}

/**
 * Whether a section is shown at all for this photo. The Histogram is not
 * shown for videos. A tagger's section shows when the photo's tags have
 * an entry for it.
 */
export function sectionShown(id: SectionId, d: PhotoDetail): boolean {
  const tagger = sectionTagger(id);
  if (tagger !== null) return d.tags?.taggers.some((t) => t.id === tagger) ?? false;
  return id !== "histogram" || d.kind !== "video";
}

/** A section's title: a tagger's is its name (the stored name for one this computer lacks). */
export function sectionTitle(id: SectionId, d: PhotoDetail): string {
  const tagger = sectionTagger(id);
  if (tagger === null) return detailsText.sections[id as FixedSectionId];
  return d.tags?.taggers.find((t) => t.id === tagger)?.name ?? tagger;
}

/**
 * A stored order made whole, as Rust reads it: unknown ids and repeats
 * dropped, tagger sections kept where they are, then every missing fixed
 * id added at the end in the default order.
 */
export function wholeOrder(stored: readonly string[] | undefined): SectionId[] {
  const order: SectionId[] = [];
  for (const id of stored ?? []) {
    if (isSectionId(id) && !order.includes(id)) order.push(id);
  }
  for (const id of SECTION_IDS) {
    if (!order.includes(id)) order.push(id);
  }
  return order;
}

/** `order` with the sections of this photo's taggers that it lacks added at the end, in list order. */
export function withTaggers(order: readonly SectionId[], d: PhotoDetail): SectionId[] {
  const out = [...order];
  for (const t of d.tags?.taggers ?? []) {
    const id = taggerSection(t.id);
    if (!out.includes(id)) out.push(id);
  }
  return out;
}

/**
 * Whether `order` is the default order: the fixed sections in their order,
 * and every tagger section after them.
 */
export function isDefaultOrder(order: readonly SectionId[]): boolean {
  const fixed = order.filter(isFixed);
  const lastFixed = order.findLastIndex((id) => isFixed(id));
  const firstTagger = order.findIndex((id) => !isFixed(id));
  return fixed.every((id, i) => id === SECTION_IDS[i]) && (firstTagger < 0 || firstTagger > lastFixed);
}

/** `order` with `id` taken out and put back just before `before`, or at the end for null. */
export function placeBefore(order: readonly SectionId[], id: SectionId, before: SectionId | null): SectionId[] {
  if (id === before) return [...order];
  const rest = order.filter((o) => o !== id);
  const at = before === null ? rest.length : rest.indexOf(before);
  return [...rest.slice(0, at), id, ...rest.slice(at)];
}

/**
 * `order` with `id` moved one place up (-1) or down (+1) among the
 * sections shown, past any hidden one (a video has no Histogram), or null
 * when it is already at that end.
 */
export function moveBy(
  order: readonly SectionId[],
  shown: readonly SectionId[],
  id: SectionId,
  step: -1 | 1,
): SectionId[] | null {
  const at = shown.indexOf(id);
  const other = shown[at + step];
  if (at < 0 || other === undefined) return null;
  return step < 0 ? placeBefore(order, id, other) : placeBefore(order, other, id);
}

/**
 * Where a dragged header drops: the slot among the sections shown, 0 (above
 * the first) to `mids.length` (below the last), from the pointer's height
 * and each section's middle.
 */
export function dropSlot(mids: readonly number[], y: number): number {
  return mids.filter((m) => m < y).length;
}

/** The order after dropping `id` into slot `slot` of `shown`. */
export function dropAt(
  order: readonly SectionId[],
  shown: readonly SectionId[],
  id: SectionId,
  slot: number,
): SectionId[] {
  return placeBefore(order, id, shown[slot] ?? null);
}

/** Whether dropping `id` into slot `slot` of `shown` leaves the order as it is. */
export function dropChangesNothing(shown: readonly SectionId[], id: SectionId, slot: number): boolean {
  const at = shown.indexOf(id);
  return slot === at || slot === at + 1;
}

export interface Sections {
  isOpen(id: SectionId): boolean;
  toggle(id: SectionId): void;
  /** Every section in the owner's order, hidden ones included. */
  order: SectionId[];
  /** Saves a new order. */
  setOrder(order: SectionId[]): void;
}

/**
 * The sections' open state and order, from the settings, with a change
 * shown at once and saved through `app_settings_set`.
 */
export function useSections(): Sections {
  const stored = useSettingsStore((s) => s.settings?.sections);
  const storedOrder = useSettingsStore((s) => s.settings?.["sections.order"]);
  const update = useSettingsStore((s) => s.update);
  const [local, setLocal] = useState<Record<string, boolean>>({});
  const [localOrder, setLocalOrder] = useState<SectionId[] | null>(null);

  const isOpen = useCallback((id: SectionId) => local[id] ?? stored?.[id] ?? true, [local, stored]);
  const toggle = useCallback(
    (id: SectionId) => {
      const next = { ...stored, ...local, [id]: !isOpen(id) };
      setLocal(next);
      void update({ sections: next });
    },
    [stored, local, isOpen, update],
  );
  const order = useMemo(() => localOrder ?? wholeOrder(storedOrder), [localOrder, storedOrder]);
  const setOrder = useCallback(
    (next: SectionId[]) => {
      setLocalOrder(next);
      void update({ "sections.order": next });
    },
    [update],
  );
  return { isOpen, toggle, order, setOrder };
}
