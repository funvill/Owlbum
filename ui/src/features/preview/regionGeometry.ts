import type { EditPlan } from "../../api/bindings/EditPlan";

export interface RegionRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface Point {
  x: number;
  y: number;
}

/** Convert a point on the edited output back to upright photo fractions. */
export function uprightPoint(point: Point, plan: EditPlan | null): Point {
  if (plan === null) return point;
  const angle = plan.angle * Math.PI / 180;
  const cos = Math.cos(angle);
  const sin = Math.sin(angle);
  const x = point.x * plan.out.w + plan.crop.left - plan.frame.w / 2;
  const y = point.y * plan.out.h + plan.crop.top - plan.frame.h / 2;
  return {
    x: 0.5 + (x * cos + y * sin) / plan.pic.w * (plan.flip ? -1 : 1),
    y: 0.5 + (-x * sin + y * cos) / plan.pic.h,
  };
}

/** Project upright photo fractions onto the cropped output, in output fractions. */
export function regionPolygon(rect: RegionRect, plan: EditPlan | null): Point[] {
  const { x, y, w, h } = rect;
  const corners = [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }];
  if (plan === null) return corners;
  const angle = plan.angle * Math.PI / 180;
  const cos = Math.cos(angle);
  const sin = Math.sin(angle);
  const project = (p: Point): Point => {
    const px = (p.x - 0.5) * plan.pic.w * (plan.flip ? -1 : 1);
    const py = (p.y - 0.5) * plan.pic.h;
    return {
      x: (px * cos - py * sin + plan.frame.w / 2 - plan.crop.left) / plan.out.w,
      y: (px * sin + py * cos + plan.frame.h / 2 - plan.crop.top) / plan.out.h,
    };
  };
  const centre = project({ x: x + w / 2, y: y + h / 2 });
  if (centre.x < 0 || centre.x > 1 || centre.y < 0 || centre.y > 1) return [];
  return corners.map(project);
}
