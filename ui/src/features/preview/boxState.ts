import { create } from "zustand";
import type { PhotoTags } from "../../api/bindings/PhotoTags";
import { onLeaveAlbum } from "../album/session";
import { useSettingsStore } from "../app/settings";

export interface BoxTarget {
  photo: number;
  tagger: string;
  label: string;
  region?: number;
}

/** The `tagger` of a face read from the file; no tagger's id has a "#". */
export const FACES = "#faces";

/** The `tagger` of the boxes a person checked or drew. */
export const PERSON = "person";

/** The id of the Faces tagger (`tagging::tagger::FACES_ID`). */
export const FACES_TAGGER = "faces";

/**
 * Whose boxes one eye shows or hides (issue 358): a tagger's id, `FACES`
 * for every face whoever found it, or `PERSON` for what a person drew.
 */
export type BoxGroup = string;

/** A box a person checked goes with the tagger that found it, while that has a section. */
export function groupOf(box: { tagger: string; source?: string | null }, tags: PhotoTags | null): BoxGroup {
  if (box.tagger !== PERSON) return box.tagger;
  const source = box.source ?? PERSON;
  return tags?.taggers.some((x) => x.id === source) ? source : PERSON;
}

/** The groups this photo has boxes of. */
export function groupsOf(tags: PhotoTags | null): Set<BoxGroup> {
  const groups = new Set<BoxGroup>();
  for (const s of tags?.taggers ?? []) if (s.regions?.some((r) => !r.part)) groups.add(s.id);
  for (const r of tags?.manual_regions ?? []) groups.add(groupOf({ ...r, tagger: PERSON }, tags));
  if (tags?.faces?.length) groups.add(FACES);
  return groups;
}

export const useBoxOverlay = create<{
  /** B hides them all, whatever each group's eye says. */
  visible: boolean;
  /** The groups that are off. */
  hidden: readonly BoxGroup[];
  hover: BoxTarget | null;
  focus: BoxTarget | null;
  selected: BoxTarget | null;
}>(() => ({ visible: true, hidden: [], hover: null, focus: null, selected: null }));

export function clearBoxSelection() {
  useBoxOverlay.setState({ hover: null, focus: null, selected: null });
}

function set(visible: boolean, hidden: readonly BoxGroup[]) {
  useBoxOverlay.setState({ visible, hidden });
  void useSettingsStore.getState().update({ "boxes.visible": visible, "boxes.hidden": [...hidden] });
}

/** The groups of the photos drawn, the top one last: the preview stays under the viewer. B acts on the top one. */
const stages: (readonly BoxGroup[])[] = [];
/** Says what a stage draws. Returns how to take it back. */
export function stageGroups(groups: readonly BoxGroup[]): () => void {
  stages.push(groups);
  return () => void stages.splice(stages.indexOf(groups), 1);
}

/** B: all the boxes off when any shows, else on. Where every eye is off, that turns this photo's on. */
export function toggleBoxes() {
  const s = useBoxOverlay.getState();
  const onStage = stages.at(-1) ?? [];
  useBoxOverlay.setState({ selected: null });
  if (onStage.length === 0 ? s.visible : onStage.some((g) => isShown(s, g))) set(false, s.hidden);
  else set(true, onStage.every((g) => s.hidden.includes(g)) ? s.hidden.filter((g) => !onStage.includes(g)) : s.hidden);
}

export const isShown = (s: { visible: boolean; hidden: readonly BoxGroup[] }, group: BoxGroup) =>
  s.visible && !s.hidden.includes(group);

/** One group on or off. While B hides them all, the others stay off. */
export function toggleGroup(group: BoxGroup, tags: PhotoTags | null) {
  const { visible, hidden } = useBoxOverlay.getState();
  useBoxOverlay.setState({ selected: null });
  if (!visible) {
    const others = [FACES, PERSON, ...(tags?.taggers.map((x) => x.id) ?? [])];
    set(true, [...new Set([...hidden, ...others])].filter((g) => g !== group));
  } else set(true, hidden.includes(group) ? hidden.filter((g) => g !== group) : [...hidden, group]);
}

/** Makes sure a group's boxes show: one of them was chosen or drawn. */
export function showGroup(group: BoxGroup, tags: PhotoTags | null) {
  if (!isShown(useBoxOverlay.getState(), group)) toggleGroup(group, tags);
}

// The choice of the last time, once the settings are loaded.
useSettingsStore.subscribe(({ settings }, before) => {
  if (settings !== null && before.settings === null) {
    useBoxOverlay.setState({ visible: settings["boxes.visible"], hidden: settings["boxes.hidden"] });
  }
});

onLeaveAlbum(async () => clearBoxSelection());
