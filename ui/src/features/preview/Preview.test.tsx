import { useBoxOverlay } from "./boxState";
import { facesText } from "../../text/faces";
import { previewText as t } from "../../text/preview";
import { taggerSectionText as d } from "../../text/details";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setApi } from "../../api";
import type { Row } from "../../api/bindings/Row";
import { createFakeApi, type FakeApi } from "../../api/fake";
import { fakePlan } from "../../api/fake/edit";
import { fakeStatus } from "../../api/fake/album";
import { fakeDetail } from "../../api/fake/photo";
import { createQueryFake, type FakePhoto } from "../../api/fake/query";
import { handlerGaps, row as keyRow } from "../../keys";
import { useSettingsStore } from "../app";
import { useSettingsOpen } from "../app/settingsOpen";
import { resetGrid, useGridStore } from "../grid";
import { seriousFindings } from "../../test/axe";
import { useAlbumStore } from "../album";
import { Review } from "../album/Review";
import { Caption } from "./Caption";
import { ZOOM_KEY_IDS, zoomKeyHandlers, type ZoomHandle } from "./ZoomStage";
import { resetImageCache, type ImageCache, type Load } from "./cache";

// jsdom has no layout: the stage measures 800 × 600 and everything else
// 1000 × 800. ResizeObserver, which jsdom lacks, is a stub the test fires.
let stageSize = { width: 800, height: 600 };
let observers: (() => void)[] = [];
class FakeResizeObserver {
  fire: () => void;
  constructor(callback: ResizeObserverCallback) {
    this.fire = () => callback([], this as unknown as ResizeObserver);
  }
  observe() {
    observers.push(this.fire);
  }
  unobserve() {}
  disconnect() {
    observers = observers.filter((f) => f !== this.fire);
  }
}

const isStage = (el: HTMLElement) => el.classList.contains("ow-zoom");

let fake: FakeApi;
const grid = () => useGridStore.getState();

function photos(n: number, change: (p: FakePhoto) => FakePhoto = (p) => p): FakePhoto[] {
  return Array.from({ length: n }, (_, i) =>
    change({ id: i + 1, rel_path: `day/p${i + 1}.jpg`, width: 4000, height: 2000 }),
  );
}

let album: ReturnType<typeof createQueryFake>;

// The image cache's loads, finished by hand: jsdom never loads a picture.
let loads: Map<string, { resolve: () => void; priority: string }>;
let started: string[];
let cache: ImageCache;
function fakeLoader(url: string, priority: "high" | "low"): Load {
  started.push(url);
  let resolve = () => {};
  const done = new Promise<void>((r) => (resolve = r));
  loads.set(url, { resolve, priority });
  return { done, cancel: () => {} };
}
const key = (url: string) => /thumb\/(tk-\d+)\/m$/.exec(url)?.[1];

function setup(list: FakePhoto[] = photos(5), detail = (id: number) => fakeDetail(id, { width: 4000, height: 2000 })) {
  album = createQueryFake(list);
  fake = createFakeApi({
    ...album.handlers,
    photo_detail: ({ id }) => detail(id),
  });
  setApi(fake);
}

async function show(id: number, onOpen?: () => void) {
  render(<Review busy={() => false} onOpen={onOpen} />);
  await waitFor(() => expect(grid().result?.count).toBeGreaterThan(0));
  act(() =>
    grid().setSelection({ current: { id, index: id - 1 }, anchor: { id, index: id - 1 }, selection: [id] }),
  );
  await waitFor(() => expect(stage().querySelector("img")).not.toBeNull());
}

const preview = () => screen.getByRole("region", { name: "Preview" });
const stage = () => preview().querySelector<HTMLElement>(".ow-zoom")!;
const picture = () => stage().querySelector<HTMLElement>(".ow-zoom__picture")!;
const images = () => [...stage().querySelectorAll<HTMLImageElement>(".ow-zoom__picture img")].map((i) => i.getAttribute("src"));
const miniMap = () => stage().querySelector<HTMLElement>(".ow-minimap");
const wheel = (deltaY: number, x = 400, y = 300) => fireEvent.wheel(stage(), { deltaY, clientX: x, clientY: y });
const zoomOf = () => Number(/scale\(([\d.]+)\)/.exec(picture().style.transform)?.[1] ?? NaN);

beforeEach(() => {
  useBoxOverlay.setState({ visible: true, hover: null, focus: null, selected: null });
  resetGrid();
  loads = new Map();
  started = [];
  cache = resetImageCache(fakeLoader);
  useSettingsStore.setState({ settings: null, error: null });
  stageSize = { width: 800, height: 600 };
  observers = [];
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  Object.defineProperty(HTMLElement.prototype, "clientWidth", {
    configurable: true,
    get(this: HTMLElement) {
      return isStage(this) ? stageSize.width : 1000;
    },
  });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", {
    configurable: true,
    get(this: HTMLElement) {
      return isStage(this) ? stageSize.height : 800;
    },
  });
  setup();
});

afterEach(() => {
  resetGrid();
  vi.unstubAllGlobals();
  delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
  delete (HTMLElement.prototype as { clientHeight?: number }).clientHeight;
});

describe("Preview", () => {
  it("shows boxes at once; pointing at one opens its card, which the pointer can reach (issue 354)", async () => {
    setup(photos(1), (id) => fakeDetail(id, {
      tags: { state: "done", colour: null, taggers: [{
        id: "objects", name: "Objects", state: "done", description: null, written_by: "Detector",
        labels: [], objects: [{ label: "dog", count: 1 }],
        regions: [{ id: 17, label: "dog", score: 0.9, x: 0.1, y: 0.2, w: 0.3, h: 0.4 }],
        error: null, can_regenerate: true, waiting_for: null,
      }] },
    }));
    await show(1);
    const box = await waitFor(() => {
      const el = stage().querySelector('[data-region="17"]');
      expect(el).not.toBeNull();
      return el!;
    });
    const card = () => screen.queryByRole("group", { name: t.boxCard("dog") });
    expect(card()).toBeNull();
    fireEvent.pointerEnter(box);
    expect(card()).toHaveTextContent(t.foundBy("Objects", 90));
    fireEvent.pointerLeave(box);
    fireEvent.pointerEnter(card()!);
    await act(() => new Promise((done) => setTimeout(done, 300)));
    expect(card()).not.toBeNull();
    fireEvent.pointerLeave(card()!);
    await waitFor(() => expect(card()).toBeNull());
    fireEvent.click(screen.getByRole("button", { name: d.hideBoxes("Objects") }));
    expect(stage().querySelector(".ow-box-overlay")).toBeNull();
    await waitFor(() => expect(fake.calls).toContainEqual({
      command: "app_settings_set", args: { patch: { "boxes.visible": true, "boxes.hidden": ["objects"] } },
    }));
  });

  it("has an eye for each model's boxes, and B for all of them (issue 358)", async () => {
    const tagger = (id: string, name: string, over: object) => ({
      id, name, state: "done" as const, description: null, written_by: "Detector", labels: [], objects: [],
      error: null, can_regenerate: true, waiting_for: null, ...over,
    });
    const at = { score: 0.9, y: 0.2, w: 0.1, h: 0.2 };
    setup(photos(1), (id) => fakeDetail(id, {
      tags: { state: "done", colour: null, taggers: [
        tagger("objects", "Objects", { objects: [{ label: "dog", count: 1 }], regions: [{ ...at, id: 1, label: "dog", x: 0 }] }),
        tagger("faces", "Faces", { objects: [{ label: "face", count: 1 }] }),
      ],
      faces: [{ ...at, id: 2, label: "", x: 0.2, source: "faces" }],
      manual_regions: [
        { ...at, id: 3, label: "cat", x: 0.4, checked: true, source: "objects" },
        { ...at, id: 4, label: "kite", x: 0.6 },
      ] },
    }));
    await show(1);
    const boxes = () => [...stage().querySelectorAll("[data-region]")].map((b) => b.getAttribute("data-region")).sort();
    const eye = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
    const b = () => fireEvent.keyDown(document.body, { key: "b" });
    await waitFor(() => expect(boxes()).toEqual(["1", "2", "3", "4"]));
    // A checked box goes with the model that found it.
    eye(d.hideBoxes("Objects"));
    expect(boxes()).toEqual(["2", "4"]);
    // The faces have one beside People too (issue 359); the two are one switch.
    expect(screen.getAllByRole("button", { name: d.hideFaces })).toHaveLength(2);
    fireEvent.click(screen.getAllByRole("button", { name: d.hideFaces })[0]!);
    expect(screen.getAllByRole("button", { name: d.showFaces })).toHaveLength(2);
    eye(d.hideDrawn);
    expect(boxes()).toEqual([]);
    // With every eye off, B turns them all on.
    b();
    expect(boxes()).toEqual(["1", "2", "3", "4"]);
    eye(d.hideBoxes("Objects"));
    b();
    expect(boxes()).toEqual([]);
    b();
    expect(boxes()).toEqual(["2", "4"]);
    // One eye while B hides them all shows that model's only.
    b();
    eye(d.showBoxes("Objects"));
    expect(boxes()).toEqual(["1", "3"]);
  });

  it("toggles model boxes with B and highlights them when their chip has focus", async () => {
    setup(photos(1), (id) => fakeDetail(id, {
      tags: { state: "done", colour: null, taggers: [{
        id: "objects", name: "Objects", state: "done", description: null, written_by: "Detector",
        labels: [], objects: [{ label: "dog", count: 1 }],
        regions: [
          { id: 17, label: "dog", score: 0.9, x: 0.1, y: 0.2, w: 0.3, h: 0.4 },
          { id: 18, label: "dog", score: 0.8, x: 0.2, y: 0.3, w: 0.1, h: 0.1 },
        ],
        error: null, can_regenerate: true, waiting_for: null,
      }] },
    }));
    await show(1);
    const toggle = await screen.findByRole("button", { name: d.hideBoxes("Objects") });
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    fireEvent.keyDown(document.body, { key: "b" });
    expect(toggle).toHaveAttribute("aria-pressed", "false");
    fireEvent.keyDown(document.body, { key: "b" });
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    const svg = stage().querySelector(".ow-box-overlay")!;
    const large = svg.querySelector('[data-region="17"]')!;
    const small = svg.querySelector('[data-region="18"]')!;
    const hitTest = vi.fn(() => [small, large]);
    Object.defineProperty(document, "elementsFromPoint", { configurable: true, value: hitTest });
    try {
      fireEvent.click(small);
      expect(useBoxOverlay.getState().selected?.region).toBe(18);
      fireEvent.click(small);
      expect(useBoxOverlay.getState().selected?.region).toBe(17);
    } finally {
      Reflect.deleteProperty(document, "elementsFromPoint");
    }
    const stroke = svg.querySelector("polygon");
    expect(stroke).toHaveAttribute("vector-effect", "non-scaling-stroke");
    wheel(-100);
    expect(Number.parseFloat((svg as SVGSVGElement).style.width)).toBeGreaterThan(800);
    fireEvent.click(toggle);
    fireEvent.focus(screen.getByRole("button", { name: "dog" }));
    expect(stage().querySelector(".ow-box-overlay__line")).not.toBeNull();
    fireEvent.blur(screen.getByRole("button", { name: "dog" }));
    expect(stage().querySelector(".ow-box-overlay")).toBeNull();
  });

  it("shows the part a label came from, which cannot be corrected (issue 330)", async () => {
    setup(photos(1), (id) => fakeDetail(id, {
      tags: { state: "done", colour: null, taggers: [{
        id: "species", name: "Species", state: "done", description: null, written_by: "Birds",
        labels: ["robin", "owl"], objects: [],
        regions: [{ id: 21, label: "robin", score: 0.91, x: 0.5, y: 0, w: 0.5, h: 0.75, part: true }],
        error: null, can_regenerate: true, waiting_for: null,
      }] },
    }));
    await show(1);
    // Not drawn among the things found (issue 354).
    await screen.findByRole("button", { name: "robin" });
    expect(screen.queryByRole("button", { name: d.hideBoxes("Species") })).toBeNull();
    expect(stage().querySelector(".ow-box-overlay")).toBeNull();
    fireEvent.focus(screen.getByRole("button", { name: "robin" }));
    expect(stage().querySelector(".ow-box-overlay__line--part")).not.toBeNull();
    fireEvent.blur(screen.getByRole("button", { name: "robin" }));
    fireEvent.focus(screen.getByRole("button", { name: "owl" }));
    expect(stage().querySelector(".ow-box-overlay")).toBeNull();

    fireEvent.click(screen.getByText("Where it looked closer"));
    fireEvent.click(screen.getByRole("button", { name: "robin, model score 91%" }));
    expect(useBoxOverlay.getState()).toMatchObject({ visible: true, selected: { region: 21 } });
    expect(stage().querySelector('[data-selected="true"]')).not.toBeNull();
    expect(screen.queryByRole("button", { name: "Rename box" })).not.toBeInTheDocument();
  });

  it("shows where the photo's People are, by name, which cannot be corrected (issue 330)", async () => {
    setup(photos(1), (id) => fakeDetail(id, {
      tags: { state: "off", colour: null, taggers: [], faces: [
        { id: 31, label: "Ada", score: null, x: 0.1, y: 0.2, w: 0.1, h: 0.2 },
        { id: 32, label: "Chloë", score: null, x: 0.6, y: 0.2, w: 0.1, h: 0.2 },
      ] },
    }));
    await show(1);
    await screen.findByRole("button", { name: d.hideFaces });
    fireEvent.click(screen.getByText("Faces"));
    fireEvent.focus(screen.getByRole("button", { name: "Ada" }));
    expect(stage().querySelectorAll(".ow-box-overlay__line")).toHaveLength(1);
    fireEvent.blur(screen.getByRole("button", { name: "Ada" }));
    fireEvent.click(screen.getByRole("button", { name: "Chloë" }));
    expect(useBoxOverlay.getState()).toMatchObject({ visible: true, selected: { region: 32 } });
    expect(stage().querySelectorAll(".ow-box-overlay__line")).toHaveLength(2);
    expect(stage().querySelector('[data-selected="true"]')).not.toBeNull();
    expect(screen.queryByRole("button", { name: "Rename box" })).not.toBeInTheDocument();
  });

  it("lists found faces by number until they are named, and keeps the card while a name is typed (issue 354)", async () => {
    setup(photos(1), (id) => fakeDetail(id, {
      tags: { state: "done", colour: null, taggers: [], faces: [
        { id: 41, label: "Ada", score: 0.9, x: 0.1, y: 0.2, w: 0.1, h: 0.2, checked: true, source: "faces" },
        { id: 42, label: "", score: 0.9, x: 0.6, y: 0.2, w: 0.1, h: 0.2, source: "faces" },
      ] },
    }));
    useAlbumStore.setState({ status: fakeStatus("C:\\Photos") });
    await show(1);
    await screen.findByRole("button", { name: d.hideFaces });
    // Something was found, so nothing has to say how to turn Faces on.
    expect(screen.queryByRole("button", { name: "Turn on Faces in Settings" })).toBeNull();
    fireEvent.click(screen.getByText("Faces"));
    fireEvent.click(screen.getByRole("button", { name: /^Face 1, no name yet/ }));
    const name = within(preview()).getByRole("textbox", { name: facesText.whoIsThis });
    expect(name).toHaveFocus();
    fireEvent.change(name, { target: { value: "Chl" } });
    fireEvent.pointerEnter(stage().querySelector('[data-region="41"]')!);
    expect(within(preview()).getByRole("textbox", { name: facesText.whoIsThis })).toHaveValue("Chl");
    act(() => name.blur());
    fireEvent.pointerEnter(stage().querySelector('[data-region="41"]')!);
    expect(within(preview()).getByRole("group", { name: t.boxCard("Ada") })).toBeInTheDocument();
    act(() => useAlbumStore.setState({ status: null }));
  });

  it("says how to turn Faces on, until a tagger finds them (issue 354)", async () => {
    setup(photos(1));
    await show(1);
    fireEvent.click(await screen.findByRole("button", { name: "Turn on Faces in Settings" }));
    expect(useSettingsOpen.getState()).toEqual({ open: true, section: "tagging" });
    act(() => useSettingsOpen.setState({ open: false }));
  });

  it("shows the hint with no current photo, and no caption", async () => {
    render(<Review busy={() => false} />);
    await waitFor(() => expect(grid().result?.count).toBe(5));
    act(() => grid().setSelection({ current: null, anchor: null, selection: [] }));
    expect(preview()).toHaveTextContent("Select a photo to see it here.");
    expect(preview().querySelector(".ow-preview__caption")).toBeNull();
  });

  it("shows the small thumbnail at once, fitted, then swaps to the medium one when it loads", async () => {
    await show(3);
    // 4000 × 2000 in 800 × 600: 800 × 400, centred.
    expect(picture().style.width).toBe("800px");
    expect(picture().style.height).toBe("400px");
    expect(picture().style.transform).toBe("translate(0px, 100px) scale(1)");
    const [small, medium] = stage().querySelectorAll<HTMLImageElement>(".ow-zoom__picture img");
    expect(small!.getAttribute("src")).toMatch(/thumb\/tk-3\/s$/);
    expect(medium!.getAttribute("src")).toMatch(/thumb\/tk-3\/m$/);
    expect(medium).not.toHaveClass("ow-zoom__img--ready");
    fireEvent.load(medium!);
    expect(medium).toHaveClass("ow-zoom__img--ready");
    expect(picture().style.transform).toBe("translate(0px, 100px) scale(1)");
    expect(within(preview()).getByText("day/p3.jpg")).toBeInTheDocument();
  });

  it("never shows another photo's picture, and a new photo starts fitted", async () => {
    await show(3);
    wheel(-100);
    expect(zoomOf()).toBeCloseTo(1.2);
    act(() => grid().setSelection({ current: { id: 4, index: 3 }, anchor: { id: 4, index: 3 }, selection: [4] }));
    await waitFor(() => expect(images().some((s) => s!.includes("tk-4"))).toBe(true));
    expect(images().every((s) => s!.includes("tk-4"))).toBe(true);
    expect(zoomOf()).toBe(1);
  });

  it("zooms with the wheel about the pointer, shows the mini map, and comes back to fit", async () => {
    await show(2);
    expect(miniMap()).toBeNull();
    const notScrolled = fireEvent.wheel(stage(), { deltaY: -100, clientX: 400, clientY: 300 });
    expect(notScrolled).toBe(false); // the wheel never scrolls the page
    expect(zoomOf()).toBeCloseTo(1.2);
    // The point under (400, 300) stays put: it was picture point (400, 200).
    expect(picture().style.transform).toBe(`translate(${400 - 400 * 1.2}px, ${300 - 200 * 1.2}px) scale(1.2)`);
    expect(miniMap()).not.toBeNull();
    wheel(100);
    expect(zoomOf()).toBe(1);
    expect(miniMap()).toBeNull();
  });

  it("zooms out below fit to a quarter, centred, with no mini map, and back to fit (issue 228)", async () => {
    const onOpen = vi.fn();
    await show(2, onOpen);
    wheel(100, 10, 10);
    expect(zoomOf()).toBeCloseTo(1 / 1.2);
    // 800 × 400 at 0.833: 666.7 × 333.3, centred in 800 × 600 wherever the pointer was.
    const z = 1 / 1.2;
    expect(picture().style.transform).toBe(
      `translate(${Number(((800 - 800 * z) / 2).toFixed(3))}px, ${Number(((600 - 400 * z) / 2).toFixed(3))}px) scale(${Number(z.toFixed(4))})`,
    );
    expect(miniMap()).toBeNull();
    expect(stage()).not.toHaveClass("ow-zoom--grab");
    for (let i = 0; i < 20; i++) wheel(100);
    expect(zoomOf()).toBe(0.25);
    expect(miniMap()).toBeNull();
    // A double-click below fit goes back to fit rather than opening the viewer.
    fireEvent.doubleClick(stage());
    expect(zoomOf()).toBe(1);
    expect(onOpen).not.toHaveBeenCalled();
    // A notch out and a notch in is fit again, exactly.
    wheel(100);
    wheel(-100);
    expect(zoomOf()).toBe(1);
  });

  it("Esc goes back to fit when zoomed in or out, and only then selects the current photo alone (#251)", async () => {
    await show(2);
    act(() => grid().setSelection({ current: { id: 2, index: 1 }, anchor: { id: 2, index: 1 }, selection: [2, 3] }));
    wheel(-100);
    expect(zoomOf()).toBeCloseTo(1.2);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(zoomOf()).toBe(1);
    expect(grid().selection).toEqual([2, 3]);
    wheel(100);
    expect(zoomOf()).toBeLessThan(1);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(zoomOf()).toBe(1);
    expect(grid().selection).toEqual([2, 3]);
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(grid().selection).toEqual([2]));
  });

  it("pans with a drag when zoomed in, and clamps", async () => {
    await show(2);
    wheel(-100);
    wheel(-100); // 1.44: 1152 × 576
    const before = picture().style.transform;
    fireEvent.pointerDown(stage(), { button: 0, clientX: 400, clientY: 300, pointerId: 1 });
    expect(stage()).toHaveClass("ow-zoom--grabbing");
    fireEvent.pointerMove(stage(), { buttons: 1, clientX: 1400, clientY: 300, pointerId: 1 });
    fireEvent.pointerUp(stage(), { clientX: 1400, clientY: 300, pointerId: 1 });
    expect(picture().style.transform).not.toBe(before);
    // Clamped at the left edge; the height (576) fits, so it is centred.
    expect(picture().style.transform).toBe("translate(0px, 12px) scale(1.44)");
  });

  it("double-click at fit opens the viewer; zoomed in it goes back to fit", async () => {
    const onOpen = vi.fn();
    await show(2, onOpen);
    wheel(-100);
    fireEvent.doubleClick(stage());
    expect(zoomOf()).toBe(1);
    expect(onOpen).not.toHaveBeenCalled();
    fireEvent.doubleClick(stage());
    expect(onOpen).toHaveBeenCalledWith({ id: 2, index: 1 });
  });

  it("goes back to fit when the stage is resized", async () => {
    await show(2);
    wheel(-100);
    stageSize = { width: 600, height: 600 };
    act(() => observers.forEach((f) => f()));
    expect(zoomOf()).toBe(1);
    expect(picture().style.width).toBe("600px");
  });

  it("asks for the full-size picture only past the medium picture's pixels", async () => {
    await show(2);
    await waitFor(() => expect(fake.calls.some((c) => c.command === "photo_detail")).toBe(true));
    // Medium is 1600 wide; fitted is 800, so the full picture is wanted above zoom 2.
    for (let i = 0; i < 3; i++) wheel(-100); // 1.728
    expect(images().some((s) => s!.includes("full/2"))).toBe(false);
    for (let i = 0; i < 2; i++) wheel(-100); // 2.49
    await waitFor(() => expect(images().some((s) => s!.includes("full/2?v=tk-2"))).toBe(true));
  });

  it("never asks for the full-size picture when the original is no larger than the medium one", async () => {
    setup(photos(5), (id) => fakeDetail(id, { width: 1200, height: 600 }));
    await show(2);
    await waitFor(() => expect(fake.calls.some((c) => c.command === "photo_detail")).toBe(true));
    for (let i = 0; i < 15; i++) wheel(-100);
    expect(zoomOf()).toBe(8);
    expect(images().some((s) => s!.includes("full/"))).toBe(false);
  });

  it("plays an animated picture's original file and zooms that same element", async () => {
    setup(photos(5, (p) => (p.id === 2 ? { ...p, duration_ms: 900 } : p)));
    await show(2);
    await waitFor(() => expect(fake.calls.some((c) => c.command === "photo_detail")).toBe(true));
    expect(images()).toEqual([expect.stringContaining("thumb/tk-2/s"), expect.stringContaining("original/2?v=tk-2")]);
    for (let i = 0; i < 6; i++) wheel(-100);
    expect(zoomOf()).toBeGreaterThan(2);
    expect(images().some((s) => s!.includes("full/") || s!.endsWith("/m"))).toBe(false);
  });

  it("shows a still with no loop length as a still", async () => {
    await show(2);
    expect(images().some((s) => s!.includes("original/"))).toBe(false);
  });

  it("does not zoom a video", async () => {
    setup(photos(5, (p) => ({ ...p, kind: "video", duration_ms: 5000 })));
    await show(2);
    wheel(-100);
    expect(zoomOf()).toBe(1);
    expect(miniMap()).toBeNull();
  });

  it("shows a video's poster with a play button, and plays only when asked", async () => {
    setup(photos(5, (p) => ({ ...p, kind: "video", duration_ms: 5000 })));
    await show(2);
    expect(preview().querySelector("video")).toBeNull();
    fireEvent.click(within(preview()).getByRole("button", { name: "Play video" }));
    const video = preview().querySelector("video")!;
    expect(video.getAttribute("src")).toMatch(/video\/2$/);
    expect(video.controls).toBe(true);
    expect(video.autoplay).toBe(true);
    // Moving to another photo lets the player go.
    act(() => grid().setSelection({ current: { id: 3, index: 2 }, anchor: { id: 3, index: 2 }, selection: [3] }));
    await waitFor(() => expect(preview().querySelector("video")).toBeNull());
    expect(within(preview()).getByRole("button", { name: "Play video" })).toBeInTheDocument();
  });

  it("shows a strip of frames over a playing video: a click goes there, and Save frame saves the frame on screen", async () => {
    setup(photos(5, (p) => ({ ...p, kind: "video", duration_ms: 20000 })));
    await show(2);
    fireEvent.click(within(preview()).getByRole("button", { name: "Play video" }));
    const video = preview().querySelector("video")!;
    // jsdom plays nothing: the player's length and position are set by hand.
    let now = 0;
    Object.defineProperty(video, "duration", { configurable: true, get: () => 20 });
    Object.defineProperty(video, "currentTime", {
      configurable: true,
      get: () => now,
      set: (v: number) => {
        now = v;
      },
    });
    fireEvent(video, new Event("loadedmetadata"));
    const strip = await within(preview()).findByRole("group", { name: "Frames of the video" });
    const frames = within(strip).getAllByRole("button", { name: /^Go to / });
    expect(frames).toHaveLength(10);
    expect(frames[0]).toHaveAccessibleName("Go to 0:01");
    expect(frames[0]!.querySelector("img")!.getAttribute("src")).toMatch(/frame\/2\/1000$/);
    expect(frames[9]!.querySelector("img")!.getAttribute("src")).toMatch(/frame\/2\/19000$/);
    expect(frames[0]).toHaveAttribute("aria-current", "true");
    fireEvent.click(frames[6]!);
    expect(now).toBe(13);
    expect(frames[6]).toHaveAttribute("aria-current", "true");
    now = 83.4;
    fireEvent.click(within(strip).getByRole("button", { name: "Save frame as photo" }));
    await waitFor(() => expect(fake.calls.some((c) => c.command === "file_save_frame")).toBe(true));
    expect(fake.calls.find((c) => c.command === "file_save_frame")?.args).toEqual({ photo_id: 2, at_ms: 83400 });
  });

  it("says when a video can't be played, with Show in folder", async () => {
    setup(photos(5, (p) => ({ ...p, kind: "video", duration_ms: 5000 })));
    await show(2);
    fireEvent.click(within(preview()).getByRole("button", { name: "Play video" }));
    fireEvent.error(preview().querySelector("video")!);
    expect(preview()).toHaveTextContent("This video can't be played on this computer.");
    expect(preview().querySelector("video")).toBeNull();
    expect(stage()).not.toBeNull();
    fireEvent.click(within(preview()).getByRole("button", { name: "Show in folder" }));
    await waitFor(() => expect(fake.calls.some((c) => c.command === "file_reveal")).toBe(true));
    expect(fake.calls.find((c) => c.command === "file_reveal")?.args).toEqual({ photo_id: 2 });
  });

  it("keeps showing the photo when a re-run moves it", async () => {
    await show(3);
    act(() => void album.change((list) => [{ id: 99, rel_path: "day/a0.jpg", width: 4000, height: 2000 }, ...list]));
    act(() => void grid().refresh());
    await waitFor(() => expect(grid().current).toEqual({ id: 3, index: 3 }));
    expect(images().every((s) => s!.includes("tk-3"))).toBe(true);
    expect(images().length).toBeGreaterThan(0);
  });

  it("has no serious accessibility findings, at fit or zoomed in", async () => {
    await show(2);
    expect(await seriousFindings(preview())).toEqual([]);
    wheel(-100);
    expect(await seriousFindings(preview())).toEqual([]);
  });

  it("centres the view on the point pressed in the mini map", async () => {
    await show(2);
    wheel(-100);
    wheel(-100);
    const map = miniMap()!;
    // 160 × 80 at the stage's top-right.
    map.getBoundingClientRect = () => ({ left: 630, top: 10, width: 160, height: 80, right: 790, bottom: 90, x: 630, y: 10, toJSON() {} });
    fireEvent.pointerDown(map, { button: 0, clientX: 630, clientY: 10, pointerId: 2 });
    // The top-left corner: clamped to x = 0; the height fits, so centred.
    expect(picture().style.transform).toBe("translate(0px, 12px) scale(1.44)");
    expect(stage()).not.toHaveClass("ow-zoom--grabbing");
  });
});

describe("Preloading", () => {
  it("asks for the photo on screen first, then the next 20 and the previous 5, the next one first", async () => {
    setup(photos(40));
    const want = vi.spyOn(cache, "want");
    await show(10);
    await waitFor(() => expect(want).toHaveBeenCalled());
    const keys = want.mock.lastCall![0].map((w) => key(w.url));
    expect(keys[0]).toBe("tk-10");
    expect(keys.slice(1, 5)).toEqual(["tk-11", "tk-12", "tk-13", "tk-9"]);
    expect(keys).toHaveLength(26);
    expect(keys).toContain("tk-30");
    expect(keys).toContain("tk-5");
    expect(keys).not.toContain("tk-31");
    expect(keys).not.toContain("tk-4");
    expect(loads.get(want.mock.lastCall![0][0]!.url)!.priority).toBe("high");
  });

  it("shows a preloaded photo's medium picture at once when stepping to it, asking for nothing new for it", async () => {
    setup(photos(40));
    await show(10);
    await waitFor(() => expect(started.length).toBeGreaterThan(0));
    // Finish every load until the whole window is decoded.
    for (let round = 0; round < 10; round++) {
      await act(async () => {
        for (const l of loads.values()) l.resolve();
        await new Promise((r) => setTimeout(r, 0));
      });
    }
    expect(cache.held()).toHaveLength(26);
    const asked = started.length;
    act(() => grid().setSelection({ current: { id: 11, index: 10 }, anchor: { id: 11, index: 10 }, selection: [11] }));
    await waitFor(() => expect(images().some((s) => s!.includes("tk-11"))).toBe(true));
    // The medium picture is ready without a load event, and the small one is not even asked for.
    expect(images()).toHaveLength(1);
    expect(images()[0]).toMatch(/thumb\/tk-11\/m$/);
    expect(stage().querySelector(".ow-zoom__picture img")).toHaveClass("ow-zoom__img--ready");
    // Only the new edge of the window is loaded.
    expect(started.slice(asked).map(key)).toEqual(["tk-31"]);
  });

  it("empties when the album's photos are rekeyed", async () => {
    setup(photos(5));
    await show(2);
    await act(async () => {
      for (const l of loads.values()) l.resolve();
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(cache.ready(started.find((u) => key(u) === "tk-3")!)).toBe(true);
    const revision = album.change((list) => list);
    await act(async () => fake.emit("album_changed", { revision, reason: "info", rekeyed: [3] }));
    expect(cache.ready(started.find((u) => key(u) === "tk-3")!)).toBe(false);
    expect(cache.ready(started.find((u) => key(u) === "tk-2")!)).toBe(true);
  });
});

describe("Caption", () => {
  const base: Row = {
    id: 7,
    rel_path: "2024/Trip/IMG_0042.jpg",
    file_name: "IMG_0042.jpg",
    thumb_key: "k",
    aspect: 1.5,
    kind: "image",
    duration_ms: null,
    star: false,
    hidden: false,
    score: null,
    located: false,
    stack: null,
    edit_plan: null,
  };

  it("shows the path and the badges that apply", () => {
    render(
      <Caption
        row={{ ...base, star: true, hidden: true, stack: { id: 1, size: 5, open: true, face: false, place: 2 } }}
        selected={1}
        fullPath="D:\\Photos\\2024\\Trip\\IMG_0042.jpg"
        editTarget="album"
      />,
    );
    expect(screen.getByText("2024/Trip/IMG_0042.jpg")).toBeInTheDocument();
    expect(screen.getByText("Starred")).toBeInTheDocument();
    expect(screen.getByText("Hidden")).toBeInTheDocument();
    expect(screen.getByText("2 of 5 in stack")).toBeInTheDocument();
    expect(screen.queryByText(/selected/)).toBeNull();
    expect(screen.queryByText(/Edited/)).toBeNull();
  });

  it("starts with the selection count when more than one photo is selected, and shows the edit badge", () => {
    render(<Caption row={{ ...base, edit_plan: fakePlan() }} selected={3} fullPath={null} editTarget="file" />);
    expect(screen.getByText("3 selected ·")).toBeInTheDocument();
    expect(screen.getByText("Edited · not saved")).toBeInTheDocument();
    expect(screen.queryByText("Starred")).toBeNull();
  });
});

describe("zoom keys", () => {
  it("has a handler for each of the viewer's zoom rows, for the viewer (#22) to wire", () => {
    const rows = ZOOM_KEY_IDS.map((id) => keyRow(id));
    const handle: ZoomHandle = { zoomBy: vi.fn(), fit: vi.fn(), zoomed: () => true };
    const handlers = zoomKeyHandlers(handle);
    expect(handlerGaps(handlers, rows)).toEqual({ missing: [], unknown: [] });
    handlers["viewer.zoom_in"]();
    expect(handle.zoomBy).toHaveBeenLastCalledWith(1.2);
    handlers["viewer.zoom_out"]();
    expect(handle.zoomBy).toHaveBeenLastCalledWith(1 / 1.2);
    handlers["viewer.fit"]();
    expect(handle.fit).toHaveBeenCalled();
  });
});

describe("the photo menu on the preview", () => {
  it("opens Owlbum's menu and keeps the webview's own menu from showing too", async () => {
    setup();
    await show(2);
    const allowed = fireEvent.contextMenu(stage(), { clientX: 10, clientY: 10 });
    expect(allowed, "the default (the webview's menu) is prevented").toBe(false);
    expect(await screen.findByRole("menu")).toBeTruthy();
  });
});
