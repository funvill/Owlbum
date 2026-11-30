import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { setApi } from "../../api";
import { createFakeApi, type FakeApi } from "../../api/fake";
import { defaultSettings } from "../../api/fake/app";
import { fakePlan } from "../../api/fake/edit";
import type { PhotoEdit } from "../../api/bindings/PhotoEdit";
import type { Levels } from "../../api/bindings/Levels";
import { useSettingsStore } from "../app/settings";
import { IDENTITY, resetEditMode, useEditStore } from "./mode";
import { TONE_SECTION_KEY, ToneControls } from "./ToneControls";
import { curveValue, editorPoints, gammaAt, gammaPosition } from "./tone";

let fake: FakeApi;
const calls = (command: string) => fake.calls.filter((c) => c.command === command).map((c) => c.args);
const draft = () => useEditStore.getState().draft;
const plans = () => calls("edit_plan") as { edit: PhotoEdit }[];

function open(edit: PhotoEdit = IDENTITY, sections: Record<string, boolean> = { [TONE_SECTION_KEY]: true }) {
  useSettingsStore.setState({ settings: { ...structuredClone(defaultSettings), sections }, error: null });
  useEditStore.setState({ photoId: 1, thumbKey: "t1", draft: edit, plan: fakePlan() });
  render(<ToneControls />);
}

const withLevels = (levels: Levels): PhotoEdit => ({ ...IDENTITY, tone: { ...IDENTITY.tone, levels } });
const withCurve = (curve: [number, number][]): PhotoEdit => ({ ...IDENTITY, tone: { ...IDENTITY.tone, curve } });

function rect(el: Element, width: number, height: number) {
  vi.spyOn(el, "getBoundingClientRect").mockReturnValue({
    left: 0,
    top: 0,
    right: width,
    bottom: height,
    width,
    height,
    x: 0,
    y: 0,
    toJSON: () => ({}),
  });
}

/** The curve editor's box, 200 by 200 at the origin. */
function curveBox(): HTMLElement {
  const box = screen.getByRole("slider", { name: "Black end" }).parentElement!;
  rect(box, 200, 200);
  return box;
}

const point = (name: string) => screen.getByRole("slider", { name });

beforeEach(() => {
  resetEditMode();
  fake = createFakeApi({ edit_plan: () => fakePlan() });
  setApi(fake);
});

afterEach(() => {
  resetEditMode();
  vi.restoreAllMocks();
});

describe("The Levels and curve section", () => {
  it("is folded by default, asks for no histogram, and remembers being opened", async () => {
    open(IDENTITY, {});
    const toggle = screen.getByRole("button", { name: "Levels and curve" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("slider", { name: "Black point" })).toBeNull();
    expect(calls("photo_histogram")).toHaveLength(0);

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    expect(calls("app_settings_set")).toEqual([{ patch: { sections: { [TONE_SECTION_KEY]: true } } }]);
    await waitFor(() => expect(calls("photo_histogram")).toEqual([{ id: 1 }]));
    expect(screen.getByRole("slider", { name: "Black point" })).toBeInTheDocument();
  });
});

describe("One chart (issue 278)", () => {
  it("puts the levels' handles on a track right under the curve, on the same axis", () => {
    open();
    const box = screen.getByRole("slider", { name: "Black end" }).parentElement!;
    const track = screen.getByRole("slider", { name: "Black point" }).parentElement!;
    const chart = box.closest(".ow-tone__chart")!;
    expect(chart).not.toBeNull();
    expect(chart.contains(track)).toBe(true);
    // The curve's group comes first, the levels' track straight after it.
    expect(box.closest('[role="group"]')!.nextElementSibling).toBe(track.parentElement);
    // Only one histogram is drawn: the one behind the curve.
    expect(document.querySelectorAll(".ow-tone__levels-chart")).toHaveLength(0);
  });
});

describe("Levels", () => {
  it("steps the black and white points with the arrow keys and sends the draft to edit_plan", async () => {
    open();
    fireEvent.keyDown(point("Black point"), { key: "ArrowRight" });
    expect(draft().tone.levels.black).toBeCloseTo(1 / 255, 4);
    fireEvent.keyDown(point("White point"), { key: "ArrowLeft", shiftKey: true });
    expect(draft().tone.levels.white).toBeCloseTo(1 - 10 / 255, 4);
    expect(point("White point")).toHaveAttribute("aria-valuetext", "245");
    await waitFor(() => expect(plans().at(-1)?.edit.tone.levels).toEqual(draft().tone.levels));
  });

  it("steps in whole levels, so a hundred presses reach level 100", () => {
    open();
    for (let i = 0; i < 100; i++) fireEvent.keyDown(point("Black point"), { key: "ArrowRight" });
    expect(draft().tone.levels.black * 255).toBeCloseTo(100, 1);
    expect(point("Black point")).toHaveAttribute("aria-valuetext", "100");
  });

  it("keeps the black and white handles from crossing", () => {
    open(withLevels({ black: 0.5, white: 0.52, gamma: 1 }));
    fireEvent.keyDown(point("Black point"), { key: "ArrowRight", shiftKey: true });
    expect(draft().tone.levels.black).toBe(0.5);

    // Dragging white far left stops it 0.02 above black.
    const track = point("White point").parentElement!;
    rect(track, 255, 18);
    fireEvent.pointerDown(point("White point"), { button: 0, clientX: 133 });
    fireEvent.pointerMove(point("White point"), { clientX: 10 });
    fireEvent.pointerUp(point("White point"), { clientX: 10 });
    expect(draft().tone.levels.white).toBeCloseTo(0.52, 6);
    expect(draft().tone.levels.white - draft().tone.levels.black).toBeGreaterThanOrEqual(0.02 - 1e-9);
  });

  it("moves the midtones handle between black and white, as gamma", () => {
    open(withLevels({ black: 0.2, white: 0.8, gamma: 1 }));
    const mid = point("Midtones");
    expect(mid.style.left).toBe("50%");
    expect(mid).toHaveAttribute("aria-valuetext", "1.00");
    fireEvent.keyDown(mid, { key: "ArrowLeft" });
    expect(draft().tone.levels.gamma).toBeGreaterThan(1);

    // Dragged a quarter of the way from black to white: 0.25 becomes mid grey, gamma 2.
    rect(mid.parentElement!, 100, 18);
    fireEvent.pointerDown(mid, { button: 0, clientX: 50 });
    fireEvent.pointerMove(mid, { clientX: 35 });
    expect(draft().tone.levels.gamma).toBeCloseTo(2, 3);
    // Past the black handle it stops at the largest gamma.
    fireEvent.pointerMove(mid, { clientX: 0 });
    expect(draft().tone.levels.gamma).toBe(10);
  });

  it("Reset puts all three back", () => {
    open(withLevels({ black: 0.1, white: 0.9, gamma: 2 }));
    fireEvent.click(screen.getByRole("button", { name: "Reset levels" }));
    expect(draft().tone.levels).toEqual({ black: 0, white: 1, gamma: 1 });
  });
});

describe("The curve", () => {
  it("adds a point on the line with a click and drags it, sending the points to edit_plan", async () => {
    open();
    const box = curveBox();
    fireEvent.pointerDown(box, { button: 0, clientX: 100, clientY: 20 });
    expect(draft().tone.curve).toEqual([[0, 0], [0.5, 0.5], [1, 1]]);
    expect(point("Point 1")).toHaveFocus();
    fireEvent.pointerMove(box, { clientX: 100, clientY: 20 });
    fireEvent.pointerUp(box, { clientX: 100, clientY: 20 });
    expect(draft().tone.curve).toEqual([[0, 0], [0.5, 0.9], [1, 1]]);
    await waitFor(() => expect(plans().at(-1)?.edit.tone.curve).toEqual([[0, 0], [0.5, 0.9], [1, 1]]));
  });

  it("keeps a point between its neighbours and moves the ends only up and down", () => {
    open(withCurve([[0, 0], [0.3, 0.4], [0.6, 0.7], [1, 1]]));
    const box = curveBox();
    fireEvent.pointerDown(point("Point 1"), { button: 0, clientX: 60, clientY: 120 });
    fireEvent.pointerMove(box, { clientX: 190, clientY: 120 });
    expect(draft().tone.curve[1]![0]).toBeCloseTo(0.59, 6);
    fireEvent.pointerUp(box);

    fireEvent.pointerDown(point("White end"), { button: 0, clientX: 200, clientY: 0 });
    fireEvent.pointerMove(box, { clientX: 150, clientY: 40 });
    expect(draft().tone.curve.at(-1)).toEqual([1, 0.8]);
  });

  it("removes a point with a double-click but never an end", () => {
    open(withCurve([[0, 0], [0.5, 0.7], [1, 1]]));
    curveBox();
    fireEvent.doubleClick(point("Black end"));
    expect(draft().tone.curve).toHaveLength(3);
    fireEvent.doubleClick(point("Point 1"));
    // Just the two corners again: stored as the straight line.
    expect(draft().tone.curve).toEqual([]);
  });

  it("works from the keyboard: pick with Left and Right, move with the arrows, remove with Delete", () => {
    open(withCurve([[0, 0], [0.5, 0.7], [1, 1]]));
    const onWindow = vi.fn();
    window.addEventListener("keydown", onWindow);
    try {
      const start = point("Black end");
      expect(start).toHaveAttribute("tabindex", "0");
      expect(point("Point 1")).toHaveAttribute("tabindex", "-1");
      act(() => start.focus());

      fireEvent.keyDown(start, { key: "ArrowRight" });
      const mid = point("Point 1");
      expect(mid).toHaveFocus();
      expect(mid).toHaveAttribute("aria-valuetext", "input 50, output 70");
      fireEvent.keyDown(mid, { key: "ArrowRight", shiftKey: true });
      fireEvent.keyDown(mid, { key: "ArrowUp" });
      expect(draft().tone.curve[1]).toEqual([0.51, 0.71]);

      // The ends stay put in x.
      fireEvent.keyDown(mid, { key: "ArrowRight" });
      fireEvent.keyDown(point("White end"), { key: "ArrowLeft", shiftKey: true });
      expect(draft().tone.curve[2]).toEqual([1, 1]);
      fireEvent.keyDown(point("White end"), { key: "Delete" });
      expect(draft().tone.curve).toHaveLength(3);

      fireEvent.keyDown(point("White end"), { key: "ArrowLeft" });
      fireEvent.keyDown(point("Point 1"), { key: "Delete" });
      expect(draft().tone.curve).toEqual([]);
      expect(point("Black end")).toHaveFocus();
      // None of these keys reached edit mode's own key handler.
      expect(onWindow).not.toHaveBeenCalled();
    } finally {
      window.removeEventListener("keydown", onWindow);
    }
  });

  it("adds a point from the keyboard with Insert, halfway to the next point", () => {
    open();
    act(() => point("Black end").focus());
    fireEvent.keyDown(point("Black end"), { key: "Insert" });
    expect(draft().tone.curve).toEqual([[0, 0], [0.5, 0.5], [1, 1]]);
    expect(point("Point 1")).toHaveFocus();
  });

  it("removes the pressed point when the double-click names the box (pointer capture)", () => {
    open(withCurve([[0, 0], [0.5, 0.7], [1, 1]]));
    const box = curveBox();
    fireEvent.pointerDown(point("Point 1"), { button: 0, clientX: 100, clientY: 60 });
    fireEvent.pointerUp(box);
    fireEvent.doubleClick(box);
    expect(draft().tone.curve).toEqual([]);
  });

  it("holds at most 16 points, and Reset puts back the straight line", () => {
    const many = Array.from({ length: 16 }, (_, i) => [i / 15, i / 15] as [number, number]);
    many[1] = [1 / 15, 0.2];
    open(withCurve(many));
    const box = curveBox();
    fireEvent.pointerDown(box, { button: 0, clientX: 7, clientY: 100 });
    expect(draft().tone.curve).toHaveLength(16);
    fireEvent.click(screen.getByRole("button", { name: "Reset curve" }));
    expect(draft().tone.curve).toEqual([]);
    expect(screen.getAllByRole("slider", { name: /end|Point/ })).toHaveLength(2);
  });
});

describe("The curve and levels maths", () => {
  it("draws the curve through its points and the corners (docs/06, Tone)", () => {
    const pts = editorPoints([[0.25, 0.4], [0.75, 0.9]]);
    expect(pts).toEqual([[0, 0], [0.25, 0.4], [0.75, 0.9], [1, 1]]);
    expect(curveValue(pts, 0.25)).toBeCloseTo(0.4, 9);
    expect(curveValue(pts, 0.75)).toBeCloseTo(0.9, 9);
    expect(curveValue([], 0.3)).toBeCloseTo(0.3, 9);
  });

  it("turns the midtones position into gamma and back", () => {
    expect(gammaAt(0.25)).toBe(2);
    expect(gammaPosition(2)).toBe(0.25);
    expect(gammaAt(0.5)).toBe(1);
  });
});
