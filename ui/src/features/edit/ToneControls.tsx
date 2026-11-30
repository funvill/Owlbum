// Edit mode's Levels and curve section (docs/06-editing-and-file-actions.md,
// "Toolbar"; issue 253): the black, midtones and white handles under the
// photo's histogram, and a curve editor over a faint copy of it. Each
// change goes into the draft, which asks for a plan as the sliders do.

import {
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import type { Histogram } from "../../api/bindings/Histogram";
import type { Levels } from "../../api/bindings/Levels";
import { Button } from "../../controls";
import { Icon } from "../../icons";
import { editText as t } from "../../text/edit";
import { useSettingsStore } from "../app/settings";
import { areaPath } from "../details/HistogramChart";
import { useHistogram } from "../details/useDetail";
import { setCurve, setLevels, useEditStore } from "./mode";
import {
  addPoint,
  curveValue,
  editorPoints,
  gammaAt,
  gammaPosition,
  movePoint,
  removePoint,
  storedCurve,
  withBlack,
  withWhite,
  type Point,
} from "./tone";
import "./ToneControls.css";

/** The `sections` setting's key for this section; missing means folded. */
export const TONE_SECTION_KEY = "edit.levels_curve";

/** One arrow-key step of a curve point, in either direction. */
const CURVE_STEP = 0.01;

/** The section's open state, kept in the `sections` setting. */
function useOpen(): [boolean, () => void] {
  const stored = useSettingsStore((s) => s.settings?.sections);
  const update = useSettingsStore((s) => s.update);
  const [local, setLocal] = useState<boolean | null>(null);
  const open = local ?? stored?.[TONE_SECTION_KEY] ?? false;
  const toggle = () => {
    setLocal(!open);
    void update({ sections: { ...stored, [TONE_SECTION_KEY]: !open } });
  };
  return [open, toggle];
}

export function ToneControls() {
  const [open, toggle] = useOpen();
  const bodyId = useId();
  return (
    <div className="ow-tone">
      <button type="button" className="ow-tone__toggle" aria-expanded={open} aria-controls={open ? bodyId : undefined} onClick={toggle}>
        <Icon name={open ? "chevron-down" : "chevron-right"} size="sm" />
        {t.levelsCurve}
      </button>
      {open && (
        <div id={bodyId} className="ow-tone__body">
          <ToneBody />
        </div>
      )}
    </div>
  );
}

/** Mounted only while the section is open, so a folded one asks for no histogram. */
function ToneBody() {
  const photoId = useEditStore((s) => s.photoId);
  const thumbKey = useEditStore((s) => s.thumbKey);
  const state = useHistogram(photoId ?? 0, thumbKey);
  const histogram = state.kind === "ready" ? state.histogram : null;
  return (
    <>
      <LevelsControl histogram={histogram} />
      <CurveEditor histogram={histogram} />
    </>
  );
}

/** The faint luminance histogram behind both controls. */
function Luma({ histogram }: { histogram: Histogram | null }) {
  if (histogram === null || histogram.l.length === 0) return null;
  const max = Math.max(0, ...histogram.l);
  return (
    <svg className="ow-tone__histogram" aria-hidden="true" viewBox={`0 0 ${histogram.l.length} 80`} preserveAspectRatio="none">
      <path d={areaPath(histogram.l, max)} />
    </svg>
  );
}

type Handle = "black" | "midtones" | "white";

/** Where each handle sits on the track, as a fraction of its width. */
function handleAt(l: Levels, h: Handle): number {
  if (h === "black") return l.black;
  if (h === "white") return l.white;
  return l.black + gammaPosition(l.gamma) * (l.white - l.black);
}

/** The levels with handle `h` moved to fraction `f` of the track. */
function moveHandle(l: Levels, h: Handle, f: number): Levels {
  if (h === "black") return withBlack(l, f);
  if (h === "white") return withWhite(l, f);
  return { ...l, gamma: gammaAt((f - l.black) / (l.white - l.black)) };
}

const HANDLES: Handle[] = ["black", "midtones", "white"];

function LevelsControl({ histogram }: { histogram: Histogram | null }) {
  const levels = useEditStore((s) => s.draft.tone.levels);
  const trackRef = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: number; handle: Handle } | null>(null);
  const current = () => useEditStore.getState().draft.tone.levels;

  const fraction = (clientX: number) => {
    const r = trackRef.current?.getBoundingClientRect();
    return r === undefined || r.width <= 0 ? null : (clientX - r.left) / r.width;
  };
  const start = (h: Handle) => (e: ReactPointerEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.focus();
    drag.current = { id: e.pointerId, handle: h };
    e.currentTarget.setPointerCapture?.(e.pointerId);
  };
  const move = (e: ReactPointerEvent<HTMLElement>) => {
    const d = drag.current;
    if (d === null || d.id !== e.pointerId) return;
    const f = fraction(e.clientX);
    if (f !== null) setLevels(moveHandle(current(), d.handle, f));
  };
  const end = (e: ReactPointerEvent<HTMLElement>) => {
    if (drag.current?.id === e.pointerId) drag.current = null;
  };
  const key = (h: Handle) => (e: ReactKeyboardEvent<HTMLElement>) => {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    const dir = e.key === "ArrowLeft" || e.key === "ArrowDown" ? -1 : e.key === "ArrowRight" || e.key === "ArrowUp" ? 1 : 0;
    if (dir === 0) return;
    e.preventDefault();
    e.stopPropagation();
    const l = current();
    const big = e.shiftKey ? 10 : 1;
    if (h === "midtones") setLevels({ ...l, gamma: gammaAt(gammaPosition(l.gamma) + dir * big * 0.01) });
    // Whole levels, so repeated presses never drift between them.
    else setLevels(moveHandle(l, h, (Math.round(handleAt(l, h) * 255) + dir * big) / 255));
  };

  const values: Record<Handle, { label: string; now: number; min: number; max: number; text: string }> = {
    black: { label: t.blackPoint, now: Math.round(levels.black * 255), min: 0, max: 255, text: t.level(levels.black) },
    midtones: {
      label: t.midtones,
      now: Math.round(gammaPosition(levels.gamma) * 100),
      min: 0,
      max: 100,
      text: t.gamma(levels.gamma),
    },
    white: { label: t.whitePoint, now: Math.round(levels.white * 255), min: 0, max: 255, text: t.level(levels.white) },
  };

  return (
    <div className="ow-tone__part" role="group" aria-label={t.levels}>
      <div className="ow-tone__head">
        <span className="ow-tone__title">{t.levels}</span>
        <Button size="sm" icon="reset" onClick={() => setLevels({ black: 0, white: 1, gamma: 1 })}>
          {t.resetLevels}
        </Button>
      </div>
      <div className="ow-tone__levels-chart">
        <Luma histogram={histogram} />
      </div>
      <div ref={trackRef} className="ow-tone__track">
        {HANDLES.map((h) => (
          <span
            key={h}
            className={`ow-tone__handle ow-tone__handle--${h}`}
            style={{ left: `${handleAt(levels, h) * 100}%` }}
            role="slider"
            tabIndex={0}
            aria-label={values[h].label}
            aria-valuemin={values[h].min}
            aria-valuemax={values[h].max}
            aria-valuenow={values[h].now}
            aria-valuetext={values[h].text}
            onPointerDown={start(h)}
            onPointerMove={move}
            onPointerUp={end}
            onPointerCancel={end}
            onLostPointerCapture={end}
            onKeyDown={key(h)}
          />
        ))}
      </div>
      <div className="ow-tone__values ow-num" aria-hidden="true">
        <span>{values.black.text}</span>
        <span>{values.midtones.text}</span>
        <span>{values.white.text}</span>
      </div>
    </div>
  );
}

/** The curve's line, sampled for drawing, in a 100 by 100 box with y up. */
function linePath(points: readonly Point[]): string {
  const parts: string[] = [];
  for (let i = 0; i <= 100; i++) {
    const y = Math.min(1, Math.max(0, curveValue(points, i / 100)));
    parts.push(`${i === 0 ? "M" : "L"}${i} ${(100 - y * 100).toFixed(2)}`);
  }
  return parts.join(" ");
}

function CurveEditor({ histogram }: { histogram: Histogram | null }) {
  const curve = useEditStore((s) => s.draft.tone.curve);
  const points = editorPoints(curve);
  const [chosen, setChosen] = useState(0);
  const selected = Math.min(chosen, points.length - 1);
  const boxRef = useRef<HTMLDivElement>(null);
  const pointRefs = useRef<(HTMLSpanElement | null)[]>([]);
  const focusWanted = useRef<number | null>(null);
  const drag = useRef<{ id: number; index: number } | null>(null);
  // The point the last press hit: a captured pointer's double-click may name the box instead.
  const lastHit = useRef<number | null>(null);
  const helpId = useId();

  useEffect(() => {
    if (focusWanted.current === null) return;
    pointRefs.current[focusWanted.current]?.focus();
    focusWanted.current = null;
  });

  const current = () => editorPoints(useEditStore.getState().draft.tone.curve);
  const commit = (p: readonly Point[]) => setCurve(storedCurve(p));
  const select = (i: number) => {
    setChosen(i);
    focusWanted.current = i;
  };
  const at = (e: { clientX: number; clientY: number }): Point | null => {
    const r = boxRef.current?.getBoundingClientRect();
    if (r === undefined || r.width <= 0 || r.height <= 0) return null;
    return [(e.clientX - r.left) / r.width, 1 - (e.clientY - r.top) / r.height];
  };
  const pointOf = (target: EventTarget) => {
    const named = target instanceof HTMLElement ? target.dataset.point : undefined;
    return named === undefined ? null : Number(named);
  };

  // A press on a point picks it up; anywhere else adds a point on the line there.
  const start = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    let index = pointOf(e.target);
    lastHit.current = index;
    if (index === null) {
      const p = at(e);
      if (p === null) return;
      const added = addPoint(current(), p[0]);
      if (added === null) return;
      commit(added.points);
      index = added.index;
    }
    e.preventDefault();
    select(index);
    drag.current = { id: e.pointerId, index };
    e.currentTarget.setPointerCapture?.(e.pointerId);
  };
  const move = (e: ReactPointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (d === null || d.id !== e.pointerId) return;
    const p = at(e);
    if (p !== null) commit(movePoint(current(), d.index, p[0], p[1]));
  };
  const end = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (drag.current?.id === e.pointerId) drag.current = null;
  };
  const remove = (i: number) => {
    const p = current();
    if (i <= 0 || i >= p.length - 1) return;
    commit(removePoint(p, i));
    select(i - 1);
  };
  const onDoubleClick = (e: ReactMouseEvent<HTMLDivElement>) => {
    const i = pointOf(e.target) ?? lastHit.current;
    if (i !== null) remove(i);
  };
  const onKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    const p = current();
    const i = Math.min(selected, p.length - 1);
    const [x, y] = p[i]!;
    switch (e.key) {
      case "ArrowLeft":
        if (e.shiftKey) commit(movePoint(p, i, x - CURVE_STEP, y));
        else select(Math.max(0, i - 1));
        break;
      case "ArrowRight":
        if (e.shiftKey) commit(movePoint(p, i, x + CURVE_STEP, y));
        else select(Math.min(p.length - 1, i + 1));
        break;
      case "ArrowUp":
        commit(movePoint(p, i, x, y + CURVE_STEP));
        break;
      case "ArrowDown":
        commit(movePoint(p, i, x, y - CURVE_STEP));
        break;
      case "Insert": {
        // A point on the line halfway to the next one (or the one before, from the white end).
        const j = i === p.length - 1 ? i - 1 : i;
        const added = addPoint(p, (p[j]![0] + p[j + 1]![0]) / 2);
        if (added !== null) {
          commit(added.points);
          select(added.index);
        }
        break;
      }
      case "Delete":
      case "Backspace":
        remove(i);
        break;
      default:
        return;
    }
    e.preventDefault();
    e.stopPropagation();
  };

  const last = points.length - 1;
  const label = (i: number) => (i === 0 ? t.curveStart : i === last ? t.curveEnd : t.curvePoint(i));
  const [sx, sy] = points[selected]!;

  return (
    <div className="ow-tone__part" role="group" aria-label={t.curve}>
      <div className="ow-tone__head">
        <span className="ow-tone__title">{t.curve}</span>
        <Button size="sm" icon="reset" onClick={() => setCurve([])}>
          {t.resetCurve}
        </Button>
      </div>
      <div
        ref={boxRef}
        className="ow-tone__curve"
        onPointerDown={start}
        onPointerMove={move}
        onPointerUp={end}
        onPointerCancel={end}
        onLostPointerCapture={end}
        onDoubleClick={onDoubleClick}
        onKeyDown={onKeyDown}
      >
        <Luma histogram={histogram} />
        <svg className="ow-tone__lines" aria-hidden="true" viewBox="0 0 100 100" preserveAspectRatio="none">
          <path className="ow-tone__grid" d="M25 0V100M50 0V100M75 0V100M0 25H100M0 50H100M0 75H100" />
          <path className="ow-tone__diagonal" d="M0 100L100 0" />
          <path className="ow-tone__line" d={linePath(points)} />
        </svg>
        {points.map(([x, y], i) => (
          <span
            key={i}
            ref={(el) => {
              pointRefs.current[i] = el;
            }}
            className={`ow-tone__point${i === selected ? " ow-tone__point--selected" : ""}`}
            style={{ left: `${x * 100}%`, top: `${(1 - y) * 100}%` }}
            data-point={i}
            role="slider"
            tabIndex={i === selected ? 0 : -1}
            aria-label={label(i)}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(y * 100)}
            aria-valuetext={t.curveValue(x, y)}
            aria-describedby={helpId}
          />
        ))}
      </div>
      <span id={helpId} className="ow-visually-hidden">
        {t.curveHelp}
      </span>
      <span className="ow-visually-hidden" aria-live="off">
        {t.curveSelected(label(selected), sx, sy)}
      </span>
    </div>
  );
}
