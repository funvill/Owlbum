import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { gridText } from "../../text/grid";
import { timelineText } from "../../text/timeline";
import { useSettingsStore } from "../app";
import {
  PAD,
  STRIP_ROWS,
  anchorAfterResize,
  followScroll,
  gridLayout,
  realScroll,
  rowHeight,
  scrollRatio,
  scrollToShow,
  thumbFor,
  tileAbove,
  tileCentre,
  tilePageAway,
  toScrollTop,
  viewIndex,
  visibleRange,
  type GridLayout,
  type VisibleRange,
} from "./layout";
import { reportShown, startFocus } from "./focus";
import { HEAD, groupOfRow, rowAt, rowOf, rowTiles, rowTop, tileEnd, tileFrom } from "./groups";
import { MonthRail } from "./MonthRail";
import { railFits, railShown, railYears } from "./rail";
import { selectGroup, setGridMove } from "./selection";
import {
  animatedLabel,
  gridBlocks,
  setGridTop,
  setGridView,
  useGridStore,
} from "./store";
import { Tile, type TileActions } from "./Tile";
import "./Grid.css";

export interface GridProps extends TileActions {
  /** Whether a scan or tagging is running, which spaces re-runs a second apart. */
  busy?: () => boolean;
  /**
   * The bottom strip (docs/04-browsing.md, "Hiding and moving the panels"):
   * the same grid turned on its side. Its rows run down the strip's height
   * (one or two tiles) and it scrolls sideways; the wheel scrolls it too.
   */
  across?: boolean;
}

/** The scroll position along the grid's own axis: down, or sideways across. */
function scrollPos(el: HTMLElement, across: boolean): number {
  return across ? el.scrollLeft : el.scrollTop;
}

function setScrollPos(el: HTMLElement, across: boolean, pos: number): void {
  if (across) el.scrollLeft = pos;
  else el.scrollTop = pos;
}

/** Pixels per wheel line, for a wheel that reports lines. */
const LINE = 16;

const sameRange = (a: VisibleRange, b: VisibleRange) =>
  a.firstRow === b.firstRow &&
  a.endRow === b.endRow &&
  a.lastIndex === b.lastIndex;

/** The timeline's sticky heading: the group at the top of the view, pushed up by the next heading. */
interface Sticky {
  group: number;
  y: number;
}

/** The sticky heading for real scroll `real`, or null where none shows (the grid, or a heading in its own place). */
function stickyAt(l: GridLayout, real: number): Sticky | null {
  if (l.groups === null || l.rows === 0) return null;
  const top = real - PAD;
  const group = groupOfRow(l, rowAt(l, Math.max(0, top)));
  const own = rowTop(l, l.groups.headRows[group]!);
  if (top <= own) return null;
  const next = l.groups.headRows[group + 1];
  const y = next === undefined ? 0 : Math.min(0, rowTop(l, next) - top - HEAD);
  return { group, y };
}

const sameSticky = (a: Sticky | null, b: Sticky | null) =>
  a === b || (a !== null && b !== null && a.group === b.group && a.y === b.y);

/**
 * The grid of the current result (docs/04-browsing.md, "The grid"): a
 * scroll box in which only the rows in view, plus the overscan, exist.
 * It starts the grid store when it first mounts; the album's lifetime
 * (`useGridStore.getState().stop()` on close) belongs to the window shell.
 */
export function Grid(props: GridProps) {
  const across = props.across ?? false;
  const result = useGridStore((s) => s.result);
  const thumbSize = useGridStore((s) => s.thumbSize);
  const current = useGridStore((s) => s.current);
  const anchor = useGridStore((s) => s.anchor);
  const selection = useGridStore((s) => s.selection);
  const pending = useGridStore((s) => s.pending);
  const scroll = useGridStore((s) => s.scroll);
  const follow = useGridStore((s) => s.follow);
  const meaningStart = useGridStore((s) => s.meaningStart);
  const shapes = useGridStore((s) => s.shapes);
  useGridStore((s) => s.formats);
  const editTarget = useSettingsStore(
    (s) => s.settings?.edit_target ?? "album",
  );
  const count = result?.count ?? 0;
  const groups = result?.groups ?? null;
  // A filter that matches nothing shows a message in place of the box. The
  // box is a new element when the grid comes back, so what measures it and
  // takes its wheel is set up again (issue 195: the old box, taken out of
  // the page, measured 0 and the rows came back with no width).
  const noMatch = result !== null && count === 0 && result.album_photos > 0;

  const blocks = useMemo(() => gridBlocks(), []);
  useSyncExternalStore(
    useCallback((listener: () => void) => blocks.subscribe(listener), [blocks]),
    () => blocks.version,
  );

  const busy = useRef(props.busy);
  // The photos to tag first follow what is shown.
  useEffect(() => startFocus(), []);
  useEffect(() => {
    void useGridStore
      .getState()
      .start({ busy: () => busy.current?.() ?? false });
  }, []);
  useEffect(() => {
    busy.current = props.busy;
  });

  const boxRef = useRef<HTMLDivElement>(null);
  const layerRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const layout = useMemo(
    () =>
      gridLayout(size.width, count, thumbSize, {
        groups,
        meaningStart,
        maxCols: across ? STRIP_ROWS : Infinity,
        shapes,
      }),
    [size.width, count, thumbSize, groups, meaningStart, across, shapes],
  );
  // The timeline's month rail: a column beside the box, which narrows it.
  const years = useMemo(
    () => (groups === null ? [] : railYears(groups)),
    [groups],
  );
  const rail = !across && railShown(years);
  const [range, setRange] = useState<VisibleRange>(() =>
    visibleRange(layout, 0, 0, count),
  );
  const [sticky, setSticky] = useState<Sticky | null>(null);
  /** The group holding the top of the view, for the month rail. */
  const [topGroup, setTopGroup] = useState<number | null>(null);

  // The latest values, for the handlers attached once.
  // `at` is where the current photo is, or is going while a step waits on its row.
  const at = pending?.index ?? current?.index ?? null;
  const live = useRef({
    across,
    layout,
    size,
    count,
    at,
    anchor,
    real: 0,
    direction: 1 as 1 | -1,
    frame: 0,
  });
  // Kept up to date before any other effect of this render reads it.
  useLayoutEffect(() => {
    Object.assign(live.current, { across, layout, size, count, at, anchor });
  });

  /** The first row drawn, as committed: rows are placed relative to it. */
  const drawnFirst = useRef(0);

  /**
   * Moves the layer of rows so the drawn rows sit where they belong in the
   * box. Rows are placed from the first drawn row, so no transform is ever
   * near the real height of a very tall result.
   */
  const placeLayer = useCallback(() => {
    const el = boxRef.current;
    const layer = layerRef.current;
    if (el === null || layer === null) return;
    const v = live.current;
    const y =
      scrollPos(el, v.across) - v.real + PAD + rowTop(v.layout, drawnFirst.current);
    layer.style.transform = `translate${v.across ? "X" : "Y"}(${y}px)`;
  }, []);

  /** Reads the scroll position and works out what is drawn and wanted. */
  const update = useCallback(() => {
    const el = boxRef.current;
    if (el === null) return;
    const v = live.current;
    const viewport = v.size.height;
    const real = realScroll(scrollPos(el, v.across), v.layout, viewport);
    if (real !== v.real) v.direction = real > v.real ? 1 : -1;
    v.real = real;
    placeLayer();
    const next = visibleRange(v.layout, real, viewport, v.count);
    setRange((before) => (sameRange(before, next) ? before : next));
    reportShown(next.firstIndex, next.lastIndex);
    // The first photo in view, kept with the album's session.
    setGridTop(viewIndex(v.layout, real, viewport, v.count, null) ?? 0);
    const nextSticky = v.across ? null : stickyAt(v.layout, real);
    setSticky((before) =>
      sameSticky(before, nextSticky) ? before : nextSticky,
    );
    setTopGroup(
      v.layout.groups === null || v.layout.rows === 0
        ? null
        : groupOfRow(v.layout, rowAt(v.layout, Math.max(0, real - PAD))),
    );
    blocks.want({
      first: next.firstIndex,
      last: next.lastIndex,
      // About a viewport of tiles.
      span: Math.max(
        1,
        tileEnd(v.layout, rowAt(v.layout, Math.max(0, real - PAD) + viewport), v.count) -
          tileFrom(v.layout, rowAt(v.layout, Math.max(0, real - PAD)), v.count),
      ),
      direction: v.direction,
      current: v.at,
      anchor: v.anchor?.index ?? null,
    });
  }, [blocks, placeLayer]);

  // The tile the place is kept by while rows arrive, worked out when a re-run
  // asks: only a row of the result now held counts.
  useEffect(() => {
    setGridView(() => {
      const v = live.current;
      const index = viewIndex(v.layout, v.real, v.size.height, v.count, v.at);
      if (index === null || !blocks.fresh(index)) return null;
      const row = blocks.row(index);
      return row === undefined ? null : { id: row.id, index };
    });
    return () => setGridView(() => null);
  }, [blocks]);

  /** Sets the real scroll position. */
  const scrollReal = useCallback((real: number) => {
    const el = boxRef.current;
    if (el === null) return;
    const v = live.current;
    setScrollPos(el, v.across, toScrollTop(Math.max(0, real), v.layout, v.size.height));
  }, []);

  // The box's size. Across, the width is the strip's height (where the
  // tiles of a row sit) and the height is its width (the way it scrolls).
  useLayoutEffect(() => {
    const el = boxRef.current;
    if (el === null) return;
    const measure = () => {
      const width = across ? el.clientHeight : el.clientWidth;
      const height = across ? el.clientWidth : el.clientHeight;
      setSize((s) =>
        s.width === width && s.height === height ? s : { width, height },
      );
    };
    measure();
    if (typeof ResizeObserver === "undefined") {
      window.addEventListener("resize", measure);
      return () => window.removeEventListener("resize", measure);
    }
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [across, noMatch]);

  // Above the height limit the page scrolls by the wheel and page keys itself, in real pixels.
  useEffect(() => {
    const el = boxRef.current;
    if (el === null) return;
    const onWheel = (e: WheelEvent) => {
      const v = live.current;
      const ratio = scrollRatio(v.layout, v.size.height);
      // Across, the wheel's turn scrolls sideways.
      if ((ratio === 1 && !v.across) || e.ctrlKey) return;
      e.preventDefault();
      const unit =
        e.deltaMode === 1 ? LINE : e.deltaMode === 2 ? v.size.height : 1;
      const delta = v.across ? e.deltaY + e.deltaX : e.deltaY;
      setScrollPos(el, v.across, scrollPos(el, v.across) + (delta * unit) / ratio);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [noMatch]);

  /** Scrolls group `g`'s heading to the top of the view (the month rail). */
  const jump = useCallback(
    (g: number) => {
      const l = live.current.layout;
      const head = l.groups?.headRows[g];
      if (head === undefined) return;
      scrollReal(PAD + rowTop(l, head));
      update();
    },
    [scrollReal, update],
  );

  // Up, Down, Page Up and Page Down move the current photo by position in
  // the rows (issue 319). Across, the rows run down the strip, so Up and
  // Down stay in the strip's column.
  useEffect(
    () =>
      setGridMove((from, dir, page, x) => {
        const v = live.current;
        const l = v.layout;
        if (from >= v.count) return null;
        if (v.across && !page) {
          const tiles = rowTiles(l, rowOf(l, from));
          const next = from + dir;
          if (tiles === null || next < tiles[0] || next >= tiles[1]) return null;
          return { index: next, x: tileCentre(l, next) };
        }
        const at = x ?? tileCentre(l, from);
        const to = page
          ? tilePageAway(l, from, dir, at, v.size.height, v.count)
          : tileAbove(l, from, dir, at, v.count);
        return to === null ? null : { index: to, x: at };
      }),
    [],
  );

  // A new layout: keep the top-left photo in the top row, keep the current photo in view.
  const before = useRef<GridLayout | null>(null);
  useLayoutEffect(() => {
    const old = before.current;
    before.current = layout;
    const v = live.current;
    if (
      old !== null &&
      old.width > 0 &&
      layout.width > 0 &&
      (old.width !== layout.width || old.target !== layout.target)
    ) {
      // Rows reflow at almost any width now (issue 319): the current photo
      // is kept in view only when it was in view.
      const shown =
        v.at !== null && viewIndex(old, v.real, v.size.height, v.count, v.at) === v.at;
      scrollReal(anchorAfterResize(old, layout, v.real));
      v.real = realScroll(
        boxRef.current === null ? 0 : scrollPos(boxRef.current, v.across),
        layout,
        v.size.height,
      );
      if (shown && v.at !== null) {
        const to = scrollToShow(v.at, layout, v.real, v.size.height);
        if (to !== null) scrollReal(to);
      }
    } else if (
      old !== null &&
      old.width === 0 &&
      layout.width > 0 &&
      v.at !== null
    ) {
      // Shown again after being hidden, or moved: the current photo comes into view.
      const to = scrollToShow(v.at, layout, v.real, v.size.height);
      scrollReal(to ?? v.real);
    } else {
      // The count or the viewport changed. Above MAX_SCROLL that changes the
      // scale, so the box's scrollTop is set again for the same real place:
      // a scan adding photos does not move the view.
      scrollReal(v.real);
    }
    update();
  }, [layout, size.height, update, scrollReal]);

  // Rows arrived before the tile the place is kept by: scroll by as many rows,
  // so the photos in view stay where they were (docs/04, "When the result changes").
  useLayoutEffect(() => {
    if (follow === null) return;
    const v = live.current;
    scrollReal(followScroll(v.layout, v.real, follow.from, follow.to));
    update();
  }, [follow, scrollReal, update]);

  // Scrolling asked for by the store: to the current photo, or to the top.
  useLayoutEffect(() => {
    if (scroll === null) return;
    const v = live.current;
    if (scroll.to === "top") scrollReal(0);
    else if (v.at !== null) {
      const to = scrollToShow(v.at, v.layout, v.real, v.size.height);
      if (to !== null) scrollReal(to);
    }
    update();
  }, [scroll, scrollReal, update]);

  // The current photo or the anchor moved: their blocks are wanted and kept.
  useEffect(() => {
    update();
  }, [at, anchor, update]);

  // Keyboard focus inside the grid follows the current photo.
  useEffect(() => {
    const el = boxRef.current;
    if (el === null || at === null || !el.contains(document.activeElement))
      return;
    const tile = el.querySelector<HTMLElement>(`[data-index="${at}"]`);
    if (tile !== null && tile !== document.activeElement)
      tile.focus({ preventScroll: true });
  }, [at, range]);

  // New rows are drawn: place the layer for them.
  useLayoutEffect(() => {
    drawnFirst.current = range.firstRow;
    placeLayer();
  }, [range, layout, placeLayer]);

  const onScroll = () => {
    const v = live.current;
    if (v.frame !== 0) return;
    v.frame = requestAnimationFrame(() => {
      v.frame = 0;
      update();
    });
  };
  useEffect(() => () => cancelAnimationFrame(live.current.frame), []);

  const selected = useMemo(() => new Set(selection), [selection]);
  const actions = useRef<TileActions>(props);
  useLayoutEffect(() => {
    actions.current = props;
  });
  // One stable object, so tiles redraw only when their own props change.
  const hasMenu = props.onMenu !== undefined;
  const hasStar = props.onStar !== undefined;
  const hasStack = props.onStack !== undefined;
  const stableActions = useMemo<TileActions>(
    () => ({
      onTileClick: (at, e) => actions.current.onTileClick?.(at, e),
      onOpen: (at) => actions.current.onOpen?.(at),
      onMenu: hasMenu ? (at, e) => actions.current.onMenu?.(at, e) : undefined,
      onPress: (at, e) => actions.current.onPress?.(at, e),
      onStar: hasStar ? (row) => actions.current.onStar?.(row) : undefined,
      onStack: hasStack ? (row) => actions.current.onStack?.(row) : undefined,
    }),
    [hasMenu, hasStar, hasStack],
  );

  if (noMatch) {
    const s = useGridStore.getState();
    return (
      <div className="ow-grid ow-grid--empty">
        <p className="ow-grid__message">{gridText.noMatch}</p>
        <button
          type="button"
          className="ow-grid__link"
          onClick={() => s.setQuery({ ...s.query, filter: {}, search: null })}
        >
          {gridText.clearFilter}
        </button>
      </div>
    );
  }

  const ratio = globalThis.devicePixelRatio || 1;
  const focusIndex =
    at !== null && at >= range.firstIndex && at <= range.lastIndex
      ? at
      : range.firstIndex;
  // While a change waits on the backend, its range shows selected by index.
  const shownByIndex = (i: number) =>
    pending !== null && i >= pending.first && i <= pending.last;
  const others = pending === null || pending.add;
  const rows = [];
  const firstTop = rowTop(layout, range.firstRow);
  /** A row's size and place along the grid's axis: a column of the strip, across. */
  const place = (size: number, at: number) =>
    across
      ? { width: size, transform: `translateX(${at}px)` }
      : { height: size, transform: `translateY(${at}px)` };
  const heading = (g: number, copy = false) => {
    const group = groups?.[g];
    if (group === undefined) return null;
    return (
      <button
        type="button"
        className="ow-grid__head"
        tabIndex={copy ? -1 : undefined}
        aria-label={timelineText.selectGroup(group.key, group.photos)}
        onClick={(e) =>
          void selectGroup(group.start, group.count, e.ctrlKey || e.metaKey)
        }
      >
        {timelineText.heading(group.key, group.photos)}
      </button>
    );
  };
  // The range may be one layout behind for a render: only rows that exist are drawn.
  for (let r = range.firstRow; r < Math.min(range.endRow, layout.rows); r++) {
    if (r === layout.meaning?.noteRow) {
      // The note over the photos found by meaning (docs/04-browsing.md, "Search by meaning").
      rows.push(
        <div
          key={r}
          role="row"
          aria-rowindex={r + 1}
          className="ow-grid__row ow-grid__note-row"
          style={place(rowHeight(layout, r), rowTop(layout, r) - firstTop)}
        >
          <div role="rowheader" className="ow-grid__note-cell">
            {layout.meaning.start === 0 ? (
              // No word matches: the note opens the grid, its text at the
              // top of the row, not over an empty band (issue 262).
              <div role="note" className="ow-grid__note ow-grid__note--top">
                {gridText.onlyMeaning}
              </div>
            ) : (
              <div role="note" className="ow-grid__note">
                {gridText.alsoMeaning}
              </div>
            )}
          </div>
        </div>,
      );
      continue;
    }
    const tiles = rowTiles(layout, r);
    if (tiles === null && layout.groups === null) continue;
    if (tiles === null) {
      // A timeline heading: a click selects its group.
      rows.push(
        <div
          key={r}
          role="row"
          aria-rowindex={r + 1}
          className="ow-grid__row ow-grid__head-row"
          style={place(HEAD, rowTop(layout, r) - firstTop)}
        >
          <div role="rowheader" className="ow-grid__head-cell">
            {heading(groupOfRow(layout, r))}
          </div>
        </div>,
      );
      continue;
    }
    const [first, end] = tiles;
    const h = rowHeight(layout, r);
    const cells = [];
    for (let i = first; i < Math.min(end, count); i++) {
      const row = blocks.row(i);
      const w = layout.widths[i]!;
      cells.push(
        <Tile
          key={i}
          index={i}
          row={row}
          x={PAD + layout.xs[i]!}
          across={across}
          w={w}
          h={h}
          thumb={thumbFor(Math.max(w, h), ratio)}
          selected={
            shownByIndex(i) ||
            (others && row !== undefined && selected.has(row.id))
          }
          current={at === i}
          tabbable={i === focusIndex}
          editTarget={editTarget}
          animatedLabel={
            row === undefined ? null : animatedLabel(row.file_name)
          }
          actions={stableActions}
        />,
      );
    }
    rows.push(
      <div
        key={r}
        role="row"
        aria-rowindex={r + 1}
        className="ow-grid__row"
        style={place(h, rowTop(layout, r) - firstTop)}
      >
        {cells}
      </div>,
    );
  }

  return (
    <div className="ow-grid-frame">
      <div
        ref={boxRef}
        className={across ? "ow-grid ow-grid--across" : "ow-grid"}
        role="grid"
        aria-label={gridText.label}
        aria-multiselectable="true"
        aria-rowcount={layout.rows}
        aria-busy={result === null}
        onScroll={onScroll}
      >
        {sticky !== null && (
          // A copy of the heading in its own place, which the screen reader already has.
          <div className="ow-grid__sticky" aria-hidden="true">
            <div
              className="ow-grid__sticky-head"
              style={{ transform: `translateY(${sticky.y}px)` }}
            >
              {heading(sticky.group, true)}
            </div>
          </div>
        )}
        <div
          className="ow-grid__content"
          style={across ? { width: `${layout.height}px` } : { height: `${layout.height}px` }}
        >
          <div ref={layerRef} className="ow-grid__layer">
            {rows}
          </div>
        </div>
      </div>
      {rail && (
        <MonthRail
          years={years}
          months={railFits(years, size.height)}
          at={
            topGroup === null
              ? null
              : (groups?.[topGroup]?.key.slice(0, 7) ?? null)
          }
          onJump={jump}
        />
      )}
    </div>
  );
}
