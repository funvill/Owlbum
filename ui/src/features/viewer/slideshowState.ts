// The slideshow (docs/04-browsing.md, "Slideshow"; issue 225): F11's
// second step. Like the viewer it has no photo of its own: it shows the
// grid store's current photo and steps it, so the grid behind is in the
// right place when the slideshow ends.

import { create } from "zustand";
import { isEditing } from "../edit/mode";
import { step, stepToEnd, useGridStore } from "../grid";
import { stopVideo } from "../preview/video";
import { closeViewer } from "./store";

export interface SlideshowState {
  open: boolean;
  /** Space pauses and resumes; a paused slideshow stays on its photo. */
  paused: boolean;
}

export const useSlideshowStore = create<SlideshowState>(() => ({ open: false, paused: false }));

/**
 * Starts the slideshow on the current photo, or the first when there is
 * none. Returns false, and starts nothing, when the result is empty or a
 * photo is being edited. An open viewer gives way to it.
 */
export function startSlideshow(): boolean {
  if (useSlideshowStore.getState().open) return true;
  const grid = useGridStore.getState();
  if (isEditing() || grid.result === null || grid.result.count === 0) return false;
  closeViewer();
  const active = document.activeElement;
  if (active instanceof HTMLElement && active !== document.body) active.blur();
  stopVideo();
  if (grid.current === null && grid.pending === null) stepToEnd("first");
  useSlideshowStore.setState({ open: true, paused: false });
  return true;
}

/** Ends the slideshow: the last photo shown becomes the current photo and the whole selection. */
export function endSlideshow(): void {
  if (!useSlideshowStore.getState().open) return;
  useSlideshowStore.setState({ open: false, paused: false });
  const grid = useGridStore.getState();
  if (grid.pending === null && grid.current !== null) {
    const current = grid.current;
    grid.setSelection({ current, anchor: current, selection: [current.id] });
  }
}

export function togglePause(): void {
  useSlideshowStore.setState((s) => ({ paused: !s.paused }));
}

/**
 * One photo on or back, going round: after the last comes the first, and
 * before the first the last.
 */
export function advance(delta: -1 | 1): void {
  const { current, pending, result } = useGridStore.getState();
  const n = result?.count ?? 0;
  if (n === 0) return;
  const index = pending?.index ?? current?.index ?? null;
  if (delta === 1 && (index === null || index >= n - 1)) stepToEnd("first");
  else if (delta === -1 && (index === null || index <= 0)) stepToEnd("last");
  else step(delta);
}

/** For tests: closed, not paused. */
export function resetSlideshow(): void {
  useSlideshowStore.setState({ open: false, paused: false });
}
