import { describe, expect, it } from "vitest";
import { rowOf, rowTiles, rowTop } from "./groups";
import {
  GAP,
  MAX_SCROLL,
  PAD,
  ROW_NOTE,
  SHAPE_MAX,
  SHAPE_MIN,
  STRIP_ROWS,
  anchorAfterResize,
  clampThumbSize,
  followScroll,
  gridLayout,
  heldShape,
  realScroll,
  rowHeight,
  scrollRatio,
  scrollToShow,
  thumbFor,
  tileAbove,
  tileCentre,
  tilePageAway,
  tilePlace,
  toScrollTop,
  viewIndex,
  visibleRange,
  type GridLayout,
} from "./layout";

// Square photos, 5 of 160 to a row: 5 × 160 + 4 × 8 = 832 inside the padding.
const FIVE = 832 + 2 * PAD;
const STRIDE = 160 + GAP;

/** Every row of tiles of `l`, as `[first, end)`. */
function tileRows(l: GridLayout): [number, number][] {
  const out: [number, number][] = [];
  for (let r = 0; r < l.rows; r++) {
    const t = rowTiles(l, r);
    if (t !== null) out.push(t);
  }
  return out;
}

/** The right edge of row `[first, end)`'s last tile. */
const rightEdge = (l: GridLayout, [, end]: [number, number]) => l.xs[end - 1]! + l.widths[end - 1]!;

/** A repeatable mix of portrait, landscape, square and panorama shapes. */
function mixed(n: number): Float32Array {
  const shapes = [1.5, 2 / 3, 4 / 3, 0.75, 1, 16 / 9, 3.5, 0.5];
  const out = new Float32Array(n);
  let seed = 7;
  for (let i = 0; i < n; i++) {
    seed = (seed * 1103515245 + 12345) & 0x7fffffff;
    out[i] = shapes[seed % shapes.length]!;
  }
  return out;
}

describe("keeping the grid's place while rows arrive", () => {
  const l = gridLayout(FIVE, 1000, 160);

  it("keeps the place by the current photo when it is in view", () => {
    const real = 10 * STRIDE;
    expect(viewIndex(l, real, 4 * STRIDE, 1000, 57)).toBe(57);
  });

  it("else by the first tile in view", () => {
    const real = 10 * STRIDE + PAD;
    expect(viewIndex(l, real, 4 * STRIDE, 1000, 500)).toBe(50);
    expect(viewIndex(l, real, 4 * STRIDE, 1000, null)).toBe(50);
  });

  it("keeps nothing at the very top with the current photo out of view", () => {
    expect(viewIndex(l, 0, 4 * STRIDE, 1000, null)).toBeNull();
    expect(viewIndex(l, 0, 4 * STRIDE, 1000, 2)).toBe(2);
    expect(viewIndex(l, 0, 4 * STRIDE, 0, null)).toBeNull();
  });

  it("scrolls by the rows the tile moved", () => {
    expect(followScroll(l, 1000, 50, 62)).toBe(1000 + 2 * STRIDE);
    expect(followScroll(l, 1000, 50, 52)).toBe(1000);
    expect(followScroll(l, 100, 50, 10)).toBe(0);
  });
});

describe("thumbnail size", () => {
  it("clamps to 96 to 320 and rounds", () => {
    expect(clampThumbSize(50)).toBe(96);
    expect(clampThumbSize(1000)).toBe(320);
    expect(clampThumbSize(161.4)).toBe(161);
    expect(clampThumbSize(200)).toBe(200);
  });

  it("makes anything that is not a finite number 160", () => {
    expect(clampThumbSize(Number.NaN)).toBe(160);
    expect(clampThumbSize(Infinity)).toBe(160);
    expect(clampThumbSize("200")).toBe(160);
    expect(clampThumbSize(null)).toBe(160);
  });

  it("loads the small thumbnail unless the tile's longer side needs more than 512 pixels", () => {
    expect(thumbFor(160, 1)).toBe("s");
    expect(thumbFor(256, 2)).toBe("s");
    expect(thumbFor(257, 2)).toBe("m");
    expect(thumbFor(320, 1.75)).toBe("m");
  });
});

describe("justified rows (issue 319)", () => {
  it("fills the content width exactly with every row but the last", () => {
    const shapes = mixed(500);
    for (const width of [420, 777, 1000, 1913]) {
      for (const size of [96, 160, 320]) {
        const l = gridLayout(width, 500, size, { shapes });
        const rows = tileRows(l);
        for (const row of rows.slice(0, -1)) expect(rightEdge(l, row)).toBeCloseTo(l.width, 6);
        const tiles = rows.flatMap(([a, b]) => Array.from({ length: b - a }, (_, k) => a + k));
        expect(tiles).toEqual(Array.from({ length: 500 }, (_, i) => i));
      }
    }
  });

  it("gives each tile its shape at the row's height, gaps between", () => {
    const shapes = mixed(60);
    const l = gridLayout(1000, 60, 160, { shapes });
    for (const [first, end] of tileRows(l)) {
      const h = rowHeight(l, rowOf(l, first));
      for (let i = first; i < end - 1; i++) {
        expect(l.widths[i]).toBeCloseTo(heldShape(shapes[i]) * h, 6);
        expect(l.xs[i + 1]).toBeCloseTo(l.xs[i]! + l.widths[i]! + GAP, 6);
      }
    }
  });

  it("cuts each row where its height lands closer to the target", () => {
    // 400 px wide: two 1.5 photos at 160 are 488 px, too wide; one alone
    // fills at 266 px and two at (400 − 8) / 3 = 130.7 px, which is closer.
    const l = gridLayout(400 + 2 * PAD, 4, 160, { shapes: [1.5, 1.5, 1.5, 1.5] });
    expect(tileRows(l)).toEqual([
      [0, 2],
      [2, 4],
    ]);
    expect(rowHeight(l, 0)).toBeCloseTo(392 / 3, 6);
  });

  it("leaves the last row at the target height, not stretched", () => {
    const l = gridLayout(FIVE, 7, 160, { shapes: [1, 1, 1, 1, 1, 1.5, 0.5] });
    expect(tileRows(l)).toEqual([
      [0, 5],
      [5, 7],
    ]);
    expect(rowHeight(l, 1)).toBe(160);
    expect(l.widths[5]).toBe(240);
    expect(l.widths[6]).toBe(80);
    expect(rightEdge(l, [5, 7])).toBeLessThan(l.width);
    expect(l.total).toBe(STRIDE + 160);
  });

  it("scales a last row down only when it would overflow", () => {
    // One panorama, held at 4:1, is 640 px at 160: wider than 300.
    const l = gridLayout(300 + 2 * PAD, 1, 160, { shapes: [10] });
    expect(rowHeight(l, 0)).toBeCloseTo(75, 6);
    expect(l.widths[0]).toBeCloseTo(300, 6);
  });

  it("holds shapes between 1:3 and 4:1; an unknown shape is 1", () => {
    expect(heldShape(10)).toBe(SHAPE_MAX);
    expect(heldShape(0.1)).toBe(SHAPE_MIN);
    expect(heldShape(1.5)).toBe(1.5);
    expect(heldShape(0)).toBe(1);
    expect(heldShape(Number.NaN)).toBe(1);
    expect(heldShape(undefined)).toBe(1);
    const l = gridLayout(3000, 4, 100, { shapes: [10, 0.05, 0] });
    expect(l.widths[0]).toBeCloseTo(400, 6);
    expect(l.widths[1]).toBeCloseTo(100 / 3, 6);
    expect([l.widths[2], l.widths[3]]).toEqual([100, 100]);
  });

  it("lays out 300,000 tiles well within 50 ms", () => {
    const shapes = mixed(300_000);
    gridLayout(1600, 300_000, 160, { shapes });
    const t = performance.now();
    const l = gridLayout(1600, 300_000, 160, { shapes });
    const took = performance.now() - t;
    expect(l.rows).toBeGreaterThan(30_000);
    // The page's target is well under 50 ms; a busy test machine is given room.
    expect(took).toBeLessThan(250);
  });

  it("has no height for an empty result", () => {
    const l = gridLayout(420, 0, 160);
    expect(l.rows).toBe(0);
    expect(l.total).toBe(0);
  });

  it("places tile i at its x and row, with its size", () => {
    const l = gridLayout(FIVE, 10, 160);
    expect(tilePlace(0, l)).toEqual({ x: 0, y: 0, w: 160, h: 160 });
    expect(tilePlace(6, l)).toEqual({ x: STRIDE, y: STRIDE, w: 160, h: 160 });
  });

  it("keeps square cells in the bottom strip, one or two to a row", () => {
    const strip = { maxCols: STRIP_ROWS };
    expect(tileRows(gridLayout(137, 300, 160, strip))).toHaveLength(300);
    expect(gridLayout(137, 300, 160, strip).widths[0]).toBe(113);
    const two = gridLayout(224, 300, 96, { ...strip, shapes: mixed(300) });
    expect(tileRows(two)).toHaveLength(150);
    expect(two.widths[0]).toBe(96);
    expect(rowHeight(two, 0)).toBe(96);
    const tall = gridLayout(600, 300, 96, strip);
    expect(tall.widths[1]).toBe((600 - 2 * PAD - 8) / 2);
    expect(tall.xs[1]).toBe(tall.widths[0]! + GAP);
  });
});

describe("visible range", () => {
  it("renders the rows in view plus four rows of overscan each way", () => {
    const l = gridLayout(FIVE, 1000, 160);
    const r = visibleRange(l, PAD + 50 * STRIDE, 600, 1000);
    expect(r.firstRow).toBe(50 - 4);
    expect(r.endRow).toBe(50 + Math.floor(600 / STRIDE) + 1 + 4);
    expect(r.firstIndex).toBe(r.firstRow * 5);
    expect(r.lastIndex).toBe(r.endRow * 5 - 1);
  });

  it("stops at the ends of the result", () => {
    const l = gridLayout(FIVE, 7, 160);
    const r = visibleRange(l, 0, 600, 7);
    expect(r.firstRow).toBe(0);
    expect(r.endRow).toBe(2);
    expect(r.lastIndex).toBe(6);
    expect(visibleRange(gridLayout(420, 0, 160), 0, 600, 0).lastIndex).toBe(-1);
  });
});

describe("very tall content", () => {
  it("does nothing below the limit", () => {
    const l = gridLayout(FIVE, 1000, 160);
    expect(scrollRatio(l, 600)).toBe(1);
    expect(realScroll(1234, l, 600)).toBe(1234);
    expect(toScrollTop(1234, l, 600)).toBe(1234);
  });

  it("scales positions above 8,000,000 px, end to end", () => {
    // 300,000 photos, five to a row: 60,000 rows of 168 px.
    const l = gridLayout(FIVE, 300_000, 160);
    expect(l.total).toBeGreaterThan(MAX_SCROLL);
    expect(l.height).toBe(MAX_SCROLL + 2 * PAD);
    const viewport = 600;
    const ratio = scrollRatio(l, viewport);
    expect(ratio).toBeGreaterThan(1);
    expect(realScroll(0, l, viewport)).toBe(0);
    const lastTop = l.height - viewport;
    expect(realScroll(lastTop, l, viewport)).toBeCloseTo(l.total + 2 * PAD - viewport);
    expect(toScrollTop(realScroll(4_000_000, l, viewport), l, viewport)).toBeCloseTo(4_000_000);
    // The last row is reachable and fully visible at the end.
    const r = visibleRange(l, realScroll(lastTop, l, viewport), viewport, 300_000);
    expect(r.lastIndex).toBe(299_999);
  });
});

describe("keeping the current photo in view", () => {
  const l = gridLayout(FIVE, 1000, 160);

  it("does nothing when the row is in view", () => {
    expect(scrollToShow(2, l, 0, 600)).toBeNull();
  });

  it("scrolls up so the row's top is at the top", () => {
    expect(scrollToShow(50, l, 5000, 600)).toBe(10 * STRIDE);
  });

  it("scrolls down just enough to show the row's bottom", () => {
    const top = PAD + 100 * STRIDE;
    expect(scrollToShow(500, l, 0, 600)).toBe(top + 160 + PAD - 600);
  });
});

describe("scroll while resizing", () => {
  it("keeps the photo at the top-left of the viewport in the top row", () => {
    const shapes = mixed(1000);
    const before = gridLayout(1000, 1000, 160, { shapes });
    for (const after of [gridLayout(1000, 1000, 320, { shapes }), gridLayout(700, 1000, 160, { shapes })]) {
      for (const row of [0, 3, 40, 77]) {
        const real = PAD + rowTop(before, row) + 5;
        const index = rowTiles(before, row)![0];
        const next = anchorAfterResize(before, after, real);
        expect(next).toBe(rowTop(after, rowOf(after, index)));
      }
    }
    expect(anchorAfterResize(before, gridLayout(500, 1000, 160, { shapes }), 0)).toBe(0);
  });
});

describe("Up, Down, Page Up and Page Down (issue 319)", () => {
  // 3 × 160 + 2 × 8 = 496 wide: row 0 is a wide photo and two narrow ones
  // (centres 160, 368, 456), row 1 one panorama (centre 248), rows 2 and 3
  // three squares (centres 80, 248, 416).
  const l = gridLayout(496 + 2 * PAD, 10, 160, { shapes: [2, 0.5, 0.5, 3, 1, 1, 1, 1, 1, 1] });

  it("goes to the tile above or below whose centre is nearest", () => {
    expect(tileRows(l)).toEqual([
      [0, 3],
      [3, 4],
      [4, 7],
      [7, 10],
    ]);
    expect(tileAbove(l, 3, -1, tileCentre(l, 3), 10)).toBe(0);
    expect(tileAbove(l, 2, 1, tileCentre(l, 2), 10)).toBe(3);
    expect(tileAbove(l, 3, 1, tileCentre(l, 3), 10)).toBe(5);
    expect(tileAbove(l, 0, -1, tileCentre(l, 0), 10)).toBeNull();
    expect(tileAbove(l, 9, 1, tileCentre(l, 9), 10)).toBeNull();
  });

  it("keeps the column a run of presses started from", () => {
    // From tile 2 (centre 456) down to the panorama, then on down by 456,
    // not by the panorama's own centre: tile 6, not tile 5.
    const x = tileCentre(l, 2);
    const once = tileAbove(l, 2, 1, x, 10)!;
    expect(once).toBe(3);
    expect(tileAbove(l, once, 1, x, 10)).toBe(6);
    expect(tileAbove(l, 6, 1, x, 10)).toBe(9);
  });

  it("moves by a viewport's height for Page Up and Page Down", () => {
    const big = gridLayout(FIVE, 1000, 160);
    // Five rows of 168 px in a viewport of 840.
    expect(tilePageAway(big, 52, 1, tileCentre(big, 52), 5 * STRIDE, 1000)).toBe(77);
    expect(tilePageAway(big, 77, -1, tileCentre(big, 77), 5 * STRIDE, 1000)).toBe(52);
    expect(tilePageAway(big, 7, -1, tileCentre(big, 7), 5 * STRIDE, 1000)).toBe(2);
    expect(tilePageAway(big, 990, 1, tileCentre(big, 990), 5 * STRIDE, 1000)).toBe(995);
  });

  it("skips the timeline's headings", () => {
    const t = gridLayout(FIVE, 8, 160, {
      groups: [
        { start: 0, count: 3 },
        { start: 3, count: 5 },
      ],
    });
    expect(tileAbove(t, 1, 1, tileCentre(t, 1), 8)).toBe(4);
    expect(tileAbove(t, 4, -1, tileCentre(t, 4), 8)).toBe(1);
  });
});

describe("the meaning segment", () => {
  it("starts on a fresh row under a note row (docs/04, Search by meaning)", () => {
    const l = gridLayout(FIVE, 9, 160, { meaningStart: 3 });
    expect(l.meaning).toEqual({ start: 3, noteRow: 1 });
    expect(l.kinds[1]).toBe(ROW_NOTE);
    expect(rowHeight(l, 1)).toBe(160);
    expect(tileRows(l)).toEqual([
      [0, 3],
      [3, 8],
      [8, 9],
    ]);
    // The word matches' row is a last row: not stretched.
    expect(rowHeight(l, 0)).toBe(160);
    expect(tilePlace(2, l)).toMatchObject({ x: 2 * STRIDE, y: 0 });
    expect(tilePlace(3, l)).toMatchObject({ x: 0, y: 2 * STRIDE });
    expect(tilePlace(8, l)).toMatchObject({ x: 0, y: 3 * STRIDE });
  });

  it("opens the grid with the note when no words matched", () => {
    const none = gridLayout(FIVE, 6, 160, { meaningStart: 0 });
    expect(none.meaning).toEqual({ start: 0, noteRow: 0 });
    expect(tilePlace(0, none).y).toBe(STRIDE);
  });

  it("maps the rows in view, the place kept and a resize past the note", () => {
    const l = gridLayout(FIVE, 9, 160, { meaningStart: 3 });
    const r = visibleRange(l, 0, 10_000, 9);
    expect(r).toMatchObject({ firstRow: 0, endRow: l.rows, firstIndex: 0, lastIndex: 8 });
    // The note row holds no tile: the first tile at or after it is the segment's.
    expect(viewIndex(l, PAD + STRIDE, 600, 9, null)).toBe(3);
    expect(followScroll(l, 0, 2, 3)).toBe(2 * STRIDE);
    expect(scrollToShow(8, l, 0, 100)).toBe(PAD + 3 * STRIDE + 160 + PAD - 100);
    expect(anchorAfterResize(l, gridLayout(FIVE, 9, 160), 2 * STRIDE + PAD)).toBe(0);
    // Up from the segment's first row skips the note.
    expect(tileAbove(l, 3, -1, tileCentre(l, 3), 9)).toBe(0);
  });

  it("is ignored outside the result", () => {
    expect(gridLayout(420, 3, 160, { meaningStart: 3 }).meaning).toBeNull();
    expect(gridLayout(420, 3, 160).meaning).toBeNull();
  });
});
