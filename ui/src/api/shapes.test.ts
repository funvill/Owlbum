import { describe, expect, it } from "vitest";
import { decodeShapes, encodeShapes } from "./shapes";

describe("query_shapes' compact form (issue 319)", () => {
  it("reads what Rust writes: the palette most used first, runs folded", () => {
    const shapes = [1.5, 1.5, 1.5, 1.5, 1.5, 0.75, 1, 1.5, 0.75, 0.75];
    const t = encodeShapes(shapes);
    // The same text as owlbum_core::query::tile_shapes' own test.
    expect(t).toEqual({ palette: [1.5, 0.75, 1], runs: "A.EBCABB" });
    expect([...decodeShapes(t, 10)]).toEqual(shapes);
  });

  it("takes more digits past 32 shapes, and pads a short answer with 1", () => {
    const shapes = Array.from({ length: 2000 }, (_, i) => (i + 1) / 500);
    const back = decodeShapes(encodeShapes(shapes), 2002);
    shapes.forEach((s, i) => expect(back[i]).toBeCloseTo(s, 3));
    expect([back[2000], back[2001]]).toEqual([1, 1]);
  });

  it("keeps 300,000 tiles of a real mix small", () => {
    const common = [1.5, 2 / 3, 4 / 3, 0.75, 16 / 9, 9 / 16, 1];
    let seed = 99;
    const next = () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) >>> 16;
    const shapes: number[] = [];
    while (shapes.length < 300_000) {
      const shape = next() % 50 === 0 ? 0.3 + (next() % 4000) / 1000 : common[next() % common.length]!;
      const run = 1 + (next() % 8);
      for (let k = 0; k < run && shapes.length < 300_000; k++) shapes.push(shape);
    }
    const size = JSON.stringify(encodeShapes(shapes)).length;
    expect(size).toBeLessThan(200_000);
    expect(decodeShapes(encodeShapes(shapes), 300_000)).toHaveLength(300_000);
  });
});
