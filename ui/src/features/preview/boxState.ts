import { create } from "zustand";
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

export const useBoxOverlay = create<{
  visible: boolean;
  hover: BoxTarget | null;
  focus: BoxTarget | null;
  selected: BoxTarget | null;
}>(() => ({ visible: true, hover: null, focus: null, selected: null }));

export function clearBoxSelection() {
  useBoxOverlay.setState({ hover: null, focus: null, selected: null });
}

export function toggleBoxes() {
  const visible = !useBoxOverlay.getState().visible;
  useBoxOverlay.setState({ visible, selected: null });
  void useSettingsStore.getState().update({ "boxes.visible": visible });
}

// The choice of the last time, once the settings are loaded.
useSettingsStore.subscribe(({ settings }, before) => {
  if (settings !== null && before.settings === null) useBoxOverlay.setState({ visible: settings["boxes.visible"] });
});

onLeaveAlbum(async () => clearBoxSelection());
