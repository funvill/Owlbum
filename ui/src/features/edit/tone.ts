// The Levels and Curve controls' geometry (docs/06-editing-and-file-actions.md,
// "Tone" and "Toolbar"; issue 253). Rust clamps, smooths and draws; the
// page only keeps the handles in order and draws the curve's line.

import type { Levels } from "../../api/bindings/Levels";

/** The smallest gap between the black and white points (Rust's `LEVELS_MIN_GAP`). */
export const LEVELS_MIN_GAP = 0.02;
export const GAMMA_MIN = 0.1;
export const GAMMA_MAX = 10;
/** At most this many curve points, the two ends included (Rust's `CURVE_MAX_POINTS`). */
export const CURVE_MAX_POINTS = 16;
/** The closest two curve points may come in x, so x keeps strictly increasing. */
export const CURVE_MIN_GAP = 0.01;

export type Point = [number, number];

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
/** Four decimals, as `edit_key` writes numbers, so a drag never leaves noise in the key. */
export const round4 = (v: number) => Math.round(v * 10000) / 10000;

/** The levels with `black` moved to `v`: it stays at least the gap below white. */
export function withBlack(l: Levels, v: number): Levels {
  return { ...l, black: round4(clamp(v, 0, l.white - LEVELS_MIN_GAP)) };
}

/** The levels with `white` moved to `v`: it stays at least the gap above black. */
export function withWhite(l: Levels, v: number): Levels {
  return { ...l, white: round4(clamp(v, l.black + LEVELS_MIN_GAP, 1)) };
}

/**
 * Where the midtones handle sits, as a fraction from black to white: the
 * input that levels turn into mid grey, `0.5 ^ gamma`.
 */
export function gammaPosition(gamma: number): number {
  return Math.pow(0.5, gamma);
}

/** The gamma that puts the midtones handle at fraction `p` from black to white. */
export function gammaAt(p: number): number {
  const g = Math.log(clamp(p, 1e-6, 1 - 1e-6)) / Math.log(0.5);
  return Math.round(clamp(g, GAMMA_MIN, GAMMA_MAX) * 1000) / 1000;
}

/** The editor's points: the draft's curve with both ends, or the straight line. */
export function editorPoints(curve: readonly Point[]): Point[] {
  if (curve.length === 0) return [[0, 0], [1, 1]];
  const p = curve.map(([x, y]) => [x, y] as Point);
  if (p[0]![0] > 0) p.unshift([0, 0]);
  if (p[p.length - 1]![0] < 1) p.push([1, 1]);
  return p;
}

/** The curve to store: the straight line is empty, so identity has one form. */
export function storedCurve(points: readonly Point[]): Point[] {
  const straight = points.length === 2 && points[0]![1] === 0 && points[1]![1] === 1;
  return straight ? [] : points.map(([x, y]) => [round4(x), round4(y)] as Point);
}

/**
 * Point `i` moved towards `(x, y)`: y within 0..1, x between its
 * neighbours (an end keeps its x).
 */
export function movePoint(points: readonly Point[], i: number, x: number, y: number): Point[] {
  const last = points.length - 1;
  const nx =
    i === 0 ? 0 : i === last ? 1 : clamp(x, points[i - 1]![0] + CURVE_MIN_GAP, points[i + 1]![0] - CURVE_MIN_GAP);
  const next = points.slice();
  next[i] = [round4(nx), round4(clamp(y, 0, 1))];
  return next;
}

/**
 * A point added on the line at `x`; null when there is no room (16 points,
 * or too close to a neighbour). Answers the new points and the new index.
 */
export function addPoint(points: readonly Point[], x: number): { points: Point[]; index: number } | null {
  if (points.length >= CURVE_MAX_POINTS) return null;
  const i = points.findIndex(([px]) => px > x);
  if (i <= 0) return null;
  if (x - points[i - 1]![0] < CURVE_MIN_GAP || points[i]![0] - x < CURVE_MIN_GAP) return null;
  const next = points.slice();
  next.splice(i, 0, [round4(x), round4(clamp(curveValue(points, x), 0, 1))]);
  return { points: next, index: i };
}

/** Point `i` removed; the ends cannot be. */
export function removePoint(points: readonly Point[], i: number): Point[] {
  if (i <= 0 || i >= points.length - 1) return points.slice();
  return points.filter((_, k) => k !== i);
}

/**
 * The monotone cubic (Fritsch–Carlson) through the points, for drawing the
 * line only: the same rule as Rust's `curve_value`, which owns the pixels.
 */
export function curveValue(points: readonly Point[], v: number): number {
  const p = editorPoints(points);
  const n = p.length;
  const d: number[] = [];
  for (let k = 0; k < n - 1; k++) d.push((p[k + 1]![1] - p[k]![1]) / (p[k + 1]![0] - p[k]![0]));
  const m = new Array<number>(n).fill(0);
  m[0] = d[0]!;
  m[n - 1] = d[n - 2]!;
  for (let k = 1; k < n - 1; k++) m[k] = d[k - 1]! * d[k]! > 0 ? (d[k - 1]! + d[k]!) / 2 : 0;
  for (let k = 0; k < n - 1; k++) {
    if (d[k] === 0) {
      m[k] = 0;
      m[k + 1] = 0;
      continue;
    }
    const a = m[k]! / d[k]!;
    const b = m[k + 1]! / d[k]!;
    const r = a * a + b * b;
    if (r > 9) {
      const tau = 3 / Math.sqrt(r);
      m[k] = tau * a * d[k]!;
      m[k + 1] = tau * b * d[k]!;
    }
  }
  let k = p.findIndex((_, j) => j < n - 1 && v <= p[j + 1]![0]);
  if (k < 0) k = n - 2;
  const [x0, y0] = p[k]!;
  const [x1, y1] = p[k + 1]!;
  const h = x1 - x0;
  const t = clamp((v - x0) / h, 0, 1);
  const t2 = t * t;
  const t3 = t2 * t;
  return (2 * t3 - 3 * t2 + 1) * y0 + (t3 - 2 * t2 + t) * h * m[k]! + (-2 * t3 + 3 * t2) * y1 + (t3 - t2) * h * m[k + 1]!;
}
