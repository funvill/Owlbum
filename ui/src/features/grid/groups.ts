// The rows of the grid and the timeline (docs/04-browsing.md, "Layout
// maths" and the timeline's "Layout"). Rows are not all one height, so each
// row's top is kept and rows are found by binary search. Pure functions,
// tested without a browser; `layout.ts` builds the rows they read.

import type { GridLayout } from "./layout";

/** The height of a heading row, and of the sticky heading. */
export const HEAD = 32;
/** The space after each group. */
export const GROUP_GAP = 8;

/** Where a group's tiles are in the result: the fields of `Group` that lay it out. */
export interface GroupSpan {
  start: number;
  count: number;
}

/** The timeline's groups in a layout. */
export interface GroupRows {
  /** The row of each group's heading. */
  headRows: Int32Array;
  /** Each group's first tile and tile count. */
  starts: Int32Array;
  counts: Int32Array;
}

/** `ROW_TILES` of layout.ts, here so the two files do not import each other's values. */
const TILES = 0;

function rowsOf(l: GridLayout): GroupRows {
  if (l.groups === null) throw new Error("The layout has no groups.");
  return l.groups;
}

/** The last index in `a[0, n)` (ascending) whose value is at most `x`; 0 when none is. */
function lastAtMost(a: Float64Array | Int32Array, x: number, n = a.length): number {
  let lo = 0;
  let hi = n - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (a[mid]! <= x) lo = mid;
    else hi = mid - 1;
  }
  return Math.max(0, lo);
}

/** Row `r`'s top within the rows; the end of the rows past the last. */
export function rowTop(l: GridLayout, r: number): number {
  if (r < 0) return 0;
  return r < l.rows ? l.tops[r]! : l.total;
}

/** The row holding position `y` within the rows. */
export function rowAt(l: GridLayout, y: number): number {
  return lastAtMost(l.tops, y);
}

/** The group holding tile `index`. */
export function groupAt(l: GridLayout, index: number): number {
  return lastAtMost(rowsOf(l).starts, index);
}

/** The group row `r` belongs to. */
export function groupOfRow(l: GridLayout, r: number): number {
  return lastAtMost(rowsOf(l).headRows, r);
}

/**
 * The row of tile `index`. A heading or the note row has the same first
 * tile as the row of tiles under it, and comes before it, so the last row
 * whose first tile is at most `index` is the tile's own.
 */
export function rowOf(l: GridLayout, index: number): number {
  return lastAtMost(l.firsts, index);
}

/** The tiles of row `r`, `[first, end)`; null for a heading or the note row. */
export function rowTiles(l: GridLayout, r: number): [number, number] | null {
  if (r < 0 || r >= l.rows || l.kinds[r] !== TILES) return null;
  return [l.firsts[r]!, r + 1 < l.rows ? l.firsts[r + 1]! : l.xs.length];
}

/** The first tile in row `r` or after it; `count` when there is none. */
export function tileFrom(l: GridLayout, r: number, count: number): number {
  if (r >= l.rows) return count;
  return Math.min(count, l.firsts[Math.max(0, r)]!);
}

/** One past the last tile in row `r` or before it. */
export function tileEnd(l: GridLayout, r: number, count: number): number {
  if (r < 0) return 0;
  if (r >= l.rows) return count;
  const tiles = rowTiles(l, r);
  return Math.min(count, tiles === null ? l.firsts[r]! : tiles[1]);
}
