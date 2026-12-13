import { expect, it } from "vitest";
import { fakePlan } from "../../api/fake/edit";
import { regionPolygon, uprightPoint } from "./regionGeometry";

const region = { x: 0.125, y: 0.25, w: 0.25, h: 0.25 };

it("recovers a drawn point after mirroring, rotation and a crop", () => {
  const plan = fakePlan(400, 200, 90, {
    angle: 94, flip: true,
    crop: { left: 20, top: 60, width: 160, height: 280 },
    out: { w: 160, h: 280 },
  });
  const corner = regionPolygon(region, plan)[0]!;
  const point = uprightPoint(corner, plan);
  expect(point.x).toBeCloseTo(region.x);
  expect(point.y).toBeCloseTo(region.y);
});

it("projects the same four corners through flip, turn and crop", () => {
  const plan = fakePlan(400, 200, 90, {
    flip: true,
    crop: { left: 50, top: 150, width: 100, height: 200 },
    out: { w: 100, h: 200 },
  });
  const points = regionPolygon(region, plan);
  expect(points).toHaveLength(4);
  expect(points[0]?.x).toBeCloseTo(1);
  expect(points[0]?.y).toBeCloseTo(1);
  expect(points[2]?.x).toBeCloseTo(0.5);
  expect(points[2]?.y).toBeCloseTo(0.5);
  expect(regionPolygon(region, null)[0]).toEqual({ x: region.x, y: region.y });
});

it("keeps tilted edges and hides regions whose centre was cropped away", () => {
  const plan = fakePlan(400, 200, 5);
  const points = regionPolygon(region, plan);
  expect(points[0]?.y).not.toBeCloseTo(points[1]!.y);
  expect(regionPolygon(region, {
    ...plan, crop: { left: 300, top: 0, width: 100, height: 200 }, out: { w: 100, h: 200 },
  })).toEqual([]);
});
