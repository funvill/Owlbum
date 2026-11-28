// F11's three steps (docs/08-desktop-and-release.md, "Full screen and the
// slideshow"; owner's feedback, issue 225): the window full screen, then
// the slideshow, then the window back as it was before the first press.
// Esc leaves full screen, or the slideshow and full screen, at once.
//
// The page keeps the step; Rust only sets the window (`app_full_screen`)
// and remembers its place, size and maximised state from before.

import { useEffect } from "react";
import { create } from "zustand";
import { api, toAppError } from "../../api";
import { showToast } from "../../controls";
import { focusOf } from "../../keys";
import { endSlideshow, startSlideshow, useSlideshowStore } from "./slideshowState";

/** Where F11's cycle is: the window as it was, full screen, or the slideshow. */
export type FullScreenStep = "window" | "full" | "slideshow";

export const useFullScreenStore = create<{ step: FullScreenStep }>(() => ({ step: "window" }));

function setWindow(on: boolean): void {
  void api()
    .invoke("app_full_screen", { on })
    .catch((e: unknown) => showToast({ kind: "error", message: toAppError(e).message }));
}

/** Makes the window full screen (step 1). */
export function enterFullScreen(): void {
  if (useFullScreenStore.getState().step !== "window") return;
  useFullScreenStore.setState({ step: "full" });
  setWindow(true);
}

/** Ends a slideshow and puts the window back as it was before full screen. */
export function leaveFullScreen(): void {
  endSlideshow();
  if (useFullScreenStore.getState().step === "window") return;
  useFullScreenStore.setState({ step: "window" });
  setWindow(false);
}

/**
 * F11: full screen, then the slideshow, then the window as it was. With
 * nothing to show (no album, an empty result, edit mode) the second press
 * goes straight back to the window.
 */
export function cycleFullScreen(): void {
  const { step } = useFullScreenStore.getState();
  if (step === "window") enterFullScreen();
  else if (step === "full" && startSlideshow()) useFullScreenStore.setState({ step: "slideshow" });
  else leaveFullScreen();
}

/** More > Full screen: the window alone, in or out; the slideshow is F11's. */
export function toggleFullScreen(): void {
  if (useFullScreenStore.getState().step === "window") enterFullScreen();
  else leaveFullScreen();
}

/**
 * Esc while the window is full screen (step 1) leaves full screen at once.
 * Whatever else holds Esc goes first: a dialog, a menu, the viewer, edit
 * mode, a map filling the window, or a text field. `browsing` says whether
 * the grid, timeline, map or preview has the keys now.
 */
export function useFullScreenEsc(browsing: () => boolean): void {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape" && e.key !== "Esc") return;
      if (e.defaultPrevented || e.repeat || useFullScreenStore.getState().step !== "full") return;
      if (useSlideshowStore.getState().open || !browsing()) return;
      if (document.querySelector('[aria-modal="true"],[role="menu"],.ow-map__frame--full') !== null) return;
      if (focusOf(e.target) !== "none" && focusOf(e.target) !== "control") return;
      e.preventDefault();
      e.stopPropagation();
      leaveFullScreen();
    };
    // Before the review screen's own Esc (browse.escape).
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [browsing]);
}

/** For tests: the window as it was. */
export function resetFullScreen(): void {
  useFullScreenStore.setState({ step: "window" });
}
