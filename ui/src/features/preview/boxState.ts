import { create } from "zustand";
import { onLeaveAlbum } from "../album/session";

export interface BoxTarget {
  photo: number;
  tagger: string;
  label: string;
  region?: number;
}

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
