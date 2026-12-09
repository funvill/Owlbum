// The grid's layout maths (docs/04-browsing.md, "Layout maths", "Very tall
// content", "Keeping the current photo in view" and "Thumbnail size").
// Pure functions of the box's size, the tiles' shapes and the thumbnail
// size, so they are tested without a browser.
//
// The grid and the timeline are justified rows (issue 319): each row is one
// height, each tile as wide as its photo's shape at that height, and a full
// row is scaled to fill the width exactly. One row model serves both: each
// row's top, height, kind and first tile, and each tile's x and width. Rows
// are found by binary search, so nothing here walks the whole result except
// `gridLayout` itself.
//
// Positions are "real" pixels of the whole content: the 12 px padding,
// then every row. Above MAX_SCROLL the scroll box is shorter than that and
// `realScroll` maps its scrollTop onto the real position.

import { GROUP_GAP, HEAD, rowAt, rowOf, rowTop, tileEnd, tileFrom, type GroupRows, type GroupSpan } from "./groups";

/** The padding inside the scroll box (`--space-4`). */
export const PAD = 12;
/** The gap between tiles (`--space-3`). */
export const GAP = 8;
/** Rows of tiles rendered above and below the viewport. */
export const OVERSCAN_ROWS = 4;
/** The tallest box the grid makes; above it positions are scaled. */
export const MAX_SCROLL = 8_000_000;

export const THUMB_MIN = 96;
export const THUMB_MAX = 320;
export const THUMB_DEFAULT = 160;
export const THUMB_STEP = 8;
/**
 * The most tiles across the bottom strip's height (issue 216): a filmstrip
 * of one row, or two when the strip is tall enough for two at the size.
 */
export const STRIP_ROWS = 2;
/** The longest side of the small thumbnail. */
const SMALL_THUMB = 512;
/** The narrowest and widest shapes a tile takes; the picture is fitted whole inside. */
export const SHAPE_MIN = 1 / 3;
export const SHAPE_MAX = 4;

/** What a row holds. */
export const ROW_TILES = 0;
export const ROW_HEAD = 1;
export const ROW_NOTE = 2;

/** `min(320, max(96, round(x)))`; anything that is not a finite number is 160. */
export function clampThumbSize(x: unknown): number {
  if (typeof x !== "number" || !Number.isFinite(x)) return THUMB_DEFAULT;
  return Math.min(THUMB_MAX, Math.max(THUMB_MIN, Math.round(x)));
}

/** Which thumbnail a tile loads: small unless its longer side needs more than 512 pixels. */
export function thumbFor(longer: number, devicePixelRatio: number): "s" | "m" {
  return longer * devicePixelRatio > SMALL_THUMB ? "m" : "s";
}

/** The shape a tile is laid out at: held between 1:3 and 4:1; 1 when not known. */
export function heldShape(shape: number | undefined): number {
  if (shape === undefined || !Number.isFinite(shape) || shape <= 0) return 1;
  return Math.min(SHAPE_MAX, Math.max(SHAPE_MIN, shape));
}

export interface GridLayout {
  /** Content width inside the padding. */
  width: number;
  /** The row height asked for: the thumbnail size, or the strip's cell. */
  target: number;
  /** How many rows, headings and the note row included. */
  rows: number;
  /** Height of the rows, without the padding. */
  total: number;
  /** Height of the scroll box's content: the rows and the padding, at most MAX_SCROLL and the padding. */
  height: number;
  /** Each row's top within the rows (add PAD for the box). */
  tops: Float64Array;
  /** Each row's height. */
  heights: Float64Array;
  /** Each row's first tile, or for a heading or the note row the first tile after it. */
  firsts: Int32Array;
  /** Each row's kind: ROW_TILES, ROW_HEAD or ROW_NOTE. */
  kinds: Uint8Array;
  /** Each tile's x within its row, and its width; its height is its row's. */
  xs: Float64Array;
  widths: Float64Array;
  /** The timeline's groups, with a heading row over each; null in the grid. */
  groups: GroupRows | null;
  /**
   * In the grid, the photos found by meaning: they start at tile `start`,
   * on a fresh row under the note row `noteRow` (docs/04-browsing.md,
   * "Search by meaning"). Null without them.
   */
  meaning: MeaningRows | null;
}

/** Where the meaning segment sits in the rows. */
export interface MeaningRows {
  /** The index of its first tile. */
  start: number;
  /** The note row over it. */
  noteRow: number;
}

export interface LayoutOptions {
  /** The timeline's groups: a heading row over each. */
  groups?: readonly GroupSpan[] | null;
  /** Where the photos found by meaning start, or null. */
  meaningStart?: number | null;
  /**
   * The bottom strip: tiles of one size, at most this many in a row; they
   * grow to fill it. Without it the rows are justified.
   */
  maxCols?: number;
  /** Each tile's shape (width / height); a tile past its end, or 0, is 1. */
  shapes?: ArrayLike<number> | null;
}

/**
 * The layout of `count` tiles at a thumbnail size of `tile` (the target row
 * height). With `groups` (the timeline), each group has a heading row of
 * HEAD pixels, then its tile rows, then GROUP_GAP pixels; the last row of
 * each group, like the last row of the grid, is not stretched.
 */
export function gridLayout(clientWidth: number, count: number, tile: number, options: LayoutOptions = {}): GridLayout {
  const groupSpans = options.groups ?? null;
  const shapes = options.shapes ?? null;
  const width = Math.max(0, clientWidth - 2 * PAD);
  const room = Math.max(1, width);
  const maxCols = options.maxCols ?? Infinity;
  const uniform = Number.isFinite(maxCols);
  const cols = uniform ? Math.max(1, Math.min(maxCols, Math.floor((width + GAP) / (tile + GAP)))) : 0;
  const side = uniform ? Math.max(1, (width - (cols - 1) * GAP) / cols) : 0;
  const target = uniform ? side : tile;

  const most = count + (groupSpans?.length ?? 0) + 2;
  const tops = new Float64Array(most);
  const heights = new Float64Array(most);
  const firsts = new Int32Array(most);
  const kinds = new Uint8Array(most);
  const xs = new Float64Array(count);
  const widths = new Float64Array(count);
  let r = 0;
  let y = 0;

  const push = (h: number, first: number, kind: number) => {
    tops[r] = y;
    heights[r] = h;
    firsts[r] = first;
    kinds[r++] = kind;
  };
  const shapeOf = (i: number) => (shapes === null ? 1 : heldShape(shapes[i]));

  /** Lays out tiles `[from, to)` from `y`, each row followed by GAP. */
  const lay = (from: number, to: number) => {
    let i = from;
    while (i < to) {
      const first = i;
      if (uniform) {
        const end = Math.min(to, i + cols);
        for (let c = 0; i < end; i++, c++) {
          xs[i] = c * (side + GAP);
          widths[i] = side;
        }
        push(side, first, ROW_TILES);
        y += side + GAP;
        continue;
      }
      // Add photos while the row is not yet full at the target height; then
      // cut where the scaled height lands closer to the target.
      let sum = 0;
      let full = false;
      while (i < to) {
        const a = shapeOf(i);
        const k = i - first;
        if (k > 0 && (sum + a) * tile + k * GAP > room) {
          const withIt = (room - k * GAP) / (sum + a);
          const without = (room - (k - 1) * GAP) / sum;
          if (Math.abs(withIt - tile) < Math.abs(without - tile)) {
            sum += a;
            i++;
          }
          full = true;
          break;
        }
        sum += a;
        i++;
      }
      const k = i - first;
      const fill = (room - (k - 1) * GAP) / sum;
      // The last row stays at the target height, scaled down only to fit.
      const h = Math.max(1, full ? fill : Math.min(tile, fill));
      let x = 0;
      for (let t = first; t < i; t++) {
        xs[t] = x;
        widths[t] = shapeOf(t) * h;
        x += widths[t]! + GAP;
      }
      // A full row ends exactly at the width, whatever the rounding.
      if (full) widths[i - 1] = Math.max(0, room - xs[i - 1]!);
      push(h, first, ROW_TILES);
      y += h + GAP;
    }
  };

  let groups: GroupRows | null = null;
  let meaning: MeaningRows | null = null;
  let total = 0;
  if (groupSpans !== null) {
    const headRows = new Int32Array(groupSpans.length);
    const starts = new Int32Array(groupSpans.length);
    const counts = new Int32Array(groupSpans.length);
    groupSpans.forEach((g, n) => {
      headRows[n] = r;
      starts[n] = g.start;
      counts[n] = g.count;
      push(HEAD, g.start, ROW_HEAD);
      y += HEAD;
      lay(g.start, g.start + g.count);
      y += GROUP_GAP;
    });
    groups = { headRows, starts, counts };
  } else {
    const m = options.meaningStart ?? null;
    if (m !== null && m >= 0 && m < count) {
      lay(0, m);
      meaning = { start: m, noteRow: r };
      push(target, m, ROW_NOTE);
      y += target + GAP;
      lay(m, count);
    } else {
      lay(0, count);
    }
  }
  if (r > 0) total = tops[r - 1]! + heights[r - 1]!;
  const height = Math.min(total, MAX_SCROLL) + 2 * PAD;
  return {
    width,
    target,
    rows: r,
    total,
    height,
    tops: tops.slice(0, r),
    heights: heights.slice(0, r),
    firsts: firsts.slice(0, r),
    kinds: kinds.slice(0, r),
    xs,
    widths,
    groups,
    meaning,
  };
}

/** Row `r`'s height; 0 past the end. */
export function rowHeight(l: GridLayout, r: number): number {
  return r >= 0 && r < l.rows ? l.heights[r]! : 0;
}

/** Where tile `i` sits within the rows (add PAD for the box), and its size. */
export function tilePlace(i: number, l: GridLayout): { x: number; y: number; w: number; h: number } {
  const r = rowOf(l, i);
  return { x: l.xs[i] ?? 0, y: rowTop(l, r), w: l.widths[i] ?? 0, h: rowHeight(l, r) };
}

/** Real pixels moved per pixel of scrollTop: 1 below MAX_SCROLL. */
export function scrollRatio(l: GridLayout, viewport: number): number {
  if (l.total <= MAX_SCROLL) return 1;
  const real = l.total + 2 * PAD - viewport;
  const box = l.height - viewport;
  return box > 0 ? real / box : 1;
}

/** The real scroll position for the box's scrollTop. */
export function realScroll(scrollTop: number, l: GridLayout, viewport: number): number {
  return scrollTop * scrollRatio(l, viewport);
}

/** The box's scrollTop for a real scroll position. */
export function toScrollTop(real: number, l: GridLayout, viewport: number): number {
  return real / scrollRatio(l, viewport);
}

export interface VisibleRange {
  firstRow: number;
  /** One past the last row rendered. */
  endRow: number;
  firstIndex: number;
  /** The last index rendered; −1 when nothing is. */
  lastIndex: number;
}

/** The rows in view at real scroll `real`, plus the overscan. */
export function visibleRange(l: GridLayout, real: number, viewport: number, count: number): VisibleRange {
  if (l.rows === 0) return { firstRow: 0, endRow: 0, firstIndex: 0, lastIndex: -1 };
  const clamp = (v: number) => Math.min(l.rows, Math.max(0, v));
  const top = Math.max(0, real - PAD);
  const firstRow = clamp(rowAt(l, top) - OVERSCAN_ROWS);
  const endRow = clamp(rowAt(l, top + viewport) + 1 + OVERSCAN_ROWS);
  return { firstRow, endRow, firstIndex: tileFrom(l, firstRow, count), lastIndex: tileEnd(l, endRow - 1, count) - 1 };
}

/**
 * The tile the grid's place is kept by while rows arrive (docs/04-browsing.md,
 * "When the result changes"): the current photo `at` when its row is in view,
 * else the first tile in view. Null at the very top with the current photo out
 * of view, so the grid stays at the top and the photos that sort first show as
 * they arrive.
 */
export function viewIndex(
  l: GridLayout,
  real: number,
  viewport: number,
  count: number,
  at: number | null,
): number | null {
  if (count === 0 || l.rows === 0) return null;
  if (at !== null && at < count) {
    const r = rowOf(l, at);
    const top = PAD + rowTop(l, r);
    if (top + rowHeight(l, r) > real && top < real + viewport) return at;
  }
  if (real <= 0) return null;
  const index = tileFrom(l, rowAt(l, Math.max(0, real - PAD)), count);
  return index < count ? index : null;
}

/** The real scroll position that keeps tile `from`, now at index `to`, where it was on screen. */
export function followScroll(l: GridLayout, real: number, from: number, to: number): number {
  if (l.rows === 0) return real;
  return Math.max(0, real + rowTop(l, rowOf(l, to)) - rowTop(l, rowOf(l, from)));
}

/**
 * The real scroll position that just shows the row of tile `index`, or
 * null when it is already in view. In the timeline the sticky heading
 * covers the top HEAD pixels.
 */
export function scrollToShow(index: number, l: GridLayout, real: number, viewport: number): number | null {
  const r = rowOf(l, index);
  const top = PAD + rowTop(l, r);
  const covered = l.groups === null ? 0 : HEAD;
  if (top - PAD - covered < real) return Math.max(0, top - PAD - covered);
  if (top + rowHeight(l, r) + PAD > real + viewport) return top + rowHeight(l, r) + PAD - viewport;
  return null;
}

/**
 * The real scroll position after the layout changed from `before` to
 * `after`, so the photo at the top-left of the viewport stays in the top row.
 */
export function anchorAfterResize(before: GridLayout, after: GridLayout, real: number): number {
  if (before.rows === 0 || after.rows === 0) return real;
  const index = tileFrom(before, rowAt(before, Math.max(0, real - PAD)), Number.MAX_SAFE_INTEGER);
  return rowTop(after, rowOf(after, index));
}

/** The next row of tiles from `r` in direction `dir`, skipping headings and the note; null at the end. */
function tileRow(l: GridLayout, r: number, dir: -1 | 1): number | null {
  for (let s = r; s >= 0 && s < l.rows; s += dir) if (l.kinds[s] === ROW_TILES) return s;
  return null;
}

/** The tile of row `r` whose horizontal centre is nearest `x`. */
function nearestIn(l: GridLayout, r: number, x: number, count: number): number {
  const first = tileFrom(l, r, count);
  const end = tileEnd(l, r, count);
  let best = first;
  let gap = Infinity;
  for (let i = first; i < end; i++) {
    const d = Math.abs(l.xs[i]! + l.widths[i]! / 2 - x);
    if (d < gap) {
      gap = d;
      best = i;
    }
  }
  return best;
}

/** The horizontal centre of tile `index`. */
export function tileCentre(l: GridLayout, index: number): number {
  return (l.xs[index] ?? 0) + (l.widths[index] ?? 0) / 2;
}

/**
 * Up or Down from tile `index`: the tile in the row above or below whose
 * horizontal centre is nearest `x` (the centre the run of presses started
 * from). Null when there is no such row.
 */
export function tileAbove(l: GridLayout, index: number, dir: -1 | 1, x: number, count: number): number | null {
  if (count === 0 || l.rows === 0) return null;
  const r = tileRow(l, rowOf(l, index) + dir, dir);
  return r === null ? null : nearestIn(l, r, x, count);
}

/**
 * Page Up or Page Down from tile `index`: the tile nearest `x` in the row a
 * viewport's height away, or the first or last row of tiles past the ends.
 */
export function tilePageAway(
  l: GridLayout,
  index: number,
  dir: -1 | 1,
  x: number,
  viewport: number,
  count: number,
): number | null {
  if (count === 0 || l.rows === 0) return null;
  const from = rowOf(l, index);
  const y = rowTop(l, from) + rowHeight(l, from) / 2 + dir * Math.max(1, viewport);
  const at = Math.min(l.rows - 1, rowAt(l, Math.max(0, y)));
  let r = tileRow(l, at, dir) ?? tileRow(l, at, dir === 1 ? -1 : 1);
  if (r === null) return null;
  // Never further back than where it started.
  if ((r - from) * dir < 0) r = from;
  return nearestIn(l, r, x, count);
}
