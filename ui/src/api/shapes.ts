// The compact form `query_shapes` answers (owlbum_core::query::tile_shapes,
// docs/05-organising.md, "Commands and events"): the distinct shapes once
// each, and the tiles as indexes into them with runs folded. `encode` is
// for the fake backend; the page only decodes.

import type { TileShapes } from "./bindings/TileShapes";

/** The digit characters: the first 32 end a number, the next 32 go on. */
const DIGITS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
/** A run is folded when the tile repeats at least this many more times. */
const FOLD_FROM = 3;
const PLACES = 10_000;

const VALUE = new Int8Array(128).fill(-1);
for (let i = 0; i < DIGITS.length; i++) VALUE[DIGITS.charCodeAt(i)] = i;

/** Every tile's shape, in order, from a `query_shapes` answer. */
export function decodeShapes(shapes: TileShapes, count: number): Float32Array {
  const out = new Float32Array(count).fill(1);
  const { palette, runs } = shapes;
  let i = 0;
  let n = 0;
  const read = () => {
    let v = 0;
    while (i < runs.length) {
      const d = VALUE[runs.charCodeAt(i++)] ?? -1;
      if (d < 0) break;
      v = v * 32 + (d % 32);
      if (d < 32) break;
    }
    return v;
  };
  while (i < runs.length && n < count) {
    if (runs.charCodeAt(i) === 46 /* "." */) {
      i++;
      const more = read();
      const last = n > 0 ? out[n - 1]! : 1;
      const end = Math.min(count, n + more);
      out.fill(last, n, end);
      n = end;
    } else {
      out[n++] = palette[read()] ?? 1;
    }
  }
  return out;
}

function number(n: number): string {
  let s = DIGITS[n % 32]!;
  n = Math.floor(n / 32);
  while (n > 0) {
    s = DIGITS[32 + (n % 32)]! + s;
    n = Math.floor(n / 32);
  }
  return s;
}

/** The answer of `query_shapes` for these shapes, as Rust writes it. */
export function encodeShapes(shapes: readonly number[]): TileShapes {
  const keys = shapes.map((s) => Math.max(1, Math.round((Number.isFinite(s) && s > 0 ? s : 1) * PLACES)));
  const uses = new Map<number, number>();
  for (const k of keys) uses.set(k, (uses.get(k) ?? 0) + 1);
  const order = [...uses].sort((a, b) => b[1] - a[1] || a[0] - b[0]).map(([k]) => k);
  const index = new Map(order.map((k, i) => [k, i]));
  const parts: string[] = [];
  for (let i = 0; i < keys.length; ) {
    const k = keys[i]!;
    let end = i + 1;
    while (end < keys.length && keys[end] === k) end++;
    const at = number(index.get(k)!);
    const more = end - i - 1;
    parts.push(more >= FOLD_FROM ? `${at}.${number(more)}` : at.repeat(more + 1));
    i = end;
  }
  return { palette: order.map((k) => k / PLACES), runs: parts.join("") };
}
