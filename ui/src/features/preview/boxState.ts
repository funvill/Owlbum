import { create } from "zustand";
import { onLeaveAlbum } from "../album/session";

export interface BoxTarget {
  photo: number;
  tagger: string;
  label: string;
  region?: number;
}

/** The `tagger` of a face read from the file; no tagger's id has a "#". */
export const FACES = "#faces";

export const useBoxOverlay = create<{
  visible: boolean;
  hover: BoxTarget | null;
  focus: BoxTarget | null;
  selected: BoxTarget | null;
}>(() => ({ visible: false, hover: null, focus: null, selected: null }));

export function clearBoxSelection() {
  useBoxOverlay.setState({ hover: null, focus: null, selected: null });
}

export function toggleBoxes() {
  useBoxOverlay.setState((s) => ({ visible: !s.visible, selected: null }));
}

onLeaveAlbum(async () => clearBoxSelection());
