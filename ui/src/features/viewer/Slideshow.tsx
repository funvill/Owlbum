// The slideshow (docs/04-browsing.md, "Slideshow"; owner's feedback, issue
// 225): the current result in its order, one photo at a time over the
// whole window, with its edit shown, moving on after the interval set in
// Settings. A small caption names each photo and fades.
//
// A video shows its poster for the interval; it does not play, so nothing
// starts sound by itself (docs/04, "Video": nothing plays by itself).

import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { layerRoot } from "../../controls";
import { slideshowCaptionMs } from "../../controls/timing";
import { matchKey, type KeyId } from "../../keys";
import { slideshowText as t } from "../../text/viewer";
import { useSettingsStore } from "../app";
import { useGridStore } from "../grid";
import { CachedZoomStage, stagePictures, usePreload, useShownRow } from "../preview";
import { leaveFullScreen } from "./fullScreen";
import { advance, togglePause, useSlideshowStore } from "./slideshowState";
import "./Slideshow.css";

/** The rows of the key table the slideshow handles. */
export const SLIDESHOW_KEY_IDS = [
  "slideshow.pause",
  "slideshow.previous",
  "slideshow.next",
  "slideshow.end",
] as const satisfies readonly KeyId[];

export type SlideshowKeyId = (typeof SLIDESHOW_KEY_IDS)[number];

/** What each slideshow row does. Esc ends the slideshow and leaves full screen at once. */
export function slideshowKeyHandlers(): Record<SlideshowKeyId, () => void> {
  return {
    "slideshow.pause": togglePause,
    "slideshow.previous": () => advance(-1),
    "slideshow.next": () => advance(1),
    "slideshow.end": leaveFullScreen,
  };
}

const isSlideshowKey = (id: KeyId): id is SlideshowKeyId => (SLIDESHOW_KEY_IDS as readonly KeyId[]).includes(id);

/** The interval when the settings are not read yet, in seconds. */
const DEFAULT_INTERVAL = 5;

export function Slideshow() {
  const open = useSlideshowStore((s) => s.open);
  // The review screen going away (the album closed) ends the slideshow and full screen.
  useEffect(
    () => () => {
      if (useSlideshowStore.getState().open) leaveFullScreen();
    },
    [],
  );
  if (!open) return null;
  return createPortal(<OpenSlideshow />, layerRoot());
}

/** Whether a dialog or menu is open over the slideshow (the shortcut overlay, say). */
function covered(self: HTMLElement | null): boolean {
  if (document.querySelector('[role="menu"]') !== null) return true;
  return [...document.querySelectorAll('[aria-modal="true"]')].some((m) => m !== self);
}

function OpenSlideshow() {
  const { current, pending, row } = useShownRow();
  const count = useGridStore((s) => s.result?.count ?? 0);
  const paused = useSlideshowStore((s) => s.paused);
  const seconds = useSettingsStore((s) => s.settings?.["slideshow.interval"] ?? DEFAULT_INTERVAL);
  const root = useRef<HTMLDivElement>(null);
  const index = pending?.index ?? current?.index ?? null;
  // The next pictures are decoded ahead, in the preview's cache.
  usePreload(index);

  // The result became empty: the slideshow and full screen end.
  const gone = (current === null && pending === null) || count === 0;
  useEffect(() => {
    if (gone) leaveFullScreen();
  }, [gone]);

  // On to the next photo after the interval; each step, by key or by
  // timer, starts the interval again. A dialog over the slideshow holds it.
  const shownId = current?.id ?? null;
  useEffect(() => {
    if (paused || shownId === null) return;
    const timer = setInterval(() => {
      if (!covered(root.current)) advance(1);
    }, seconds * 1000);
    return () => clearInterval(timer);
  }, [paused, shownId, seconds]);

  // The caption shows on each new photo and fades; it stays while paused.
  const stamp = `${shownId}:${paused}`;
  const [faded, setFaded] = useState<string | null>(null);
  useEffect(() => {
    const timer = setTimeout(() => setFaded(stamp), slideshowCaptionMs);
    return () => clearTimeout(timer);
  }, [stamp]);
  const caption = faded !== stamp;

  useEffect(() => {
    root.current?.focus();
  }, []);

  // While the slideshow is open nothing else on the page receives keys;
  // rows for every place (F11, the shortcut overlay) still reach their owners.
  const onKeyDown = useCallback((e: KeyboardEvent) => {
    const el = root.current;
    if (el === null || covered(el)) return;
    const match = matchKey(e, { place: "slideshow", focus: "none" });
    if (match !== null && match.row.place === "everywhere") return;
    e.preventDefault();
    e.stopPropagation();
    if (match !== null && match.act && isSlideshowKey(match.id)) slideshowKeyHandlers()[match.id]();
  }, []);
  useEffect(() => {
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [onKeyDown]);

  return (
    <div
      ref={root}
      className="ow-slideshow"
      role="dialog"
      aria-modal="true"
      aria-label={row?.file_name ?? t.region}
      data-keys="surface"
      tabIndex={-1}
    >
      <div className="ow-slideshow__stage">
        {row !== undefined && current !== null && (
          <CachedZoomStage
            key={`${row.id}:${row.thumb_key}:${row.edit_plan?.key ?? ""}`}
            ready={row.thumb_key !== ""}
            pictures={stagePictures(row)}
            aspect={row.aspect}
            plan={row.edit_plan}
            original={null}
            zoomable={false}
          />
        )}
      </div>
      {row !== undefined && (
        <div className={`ow-slideshow__caption${caption || paused ? "" : " ow-slideshow__caption--away"}`}>
          <span className="ow-slideshow__name">{row.file_name}</span>
          {index !== null && count > 0 && <span>{t.position(index, count)}</span>}
          {paused && <span>{t.paused}</span>}
        </div>
      )}
    </div>
  );
}
