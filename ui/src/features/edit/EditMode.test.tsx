import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setApi } from "../../api";
import { appError, createFakeApi, type FakeApi } from "../../api/fake";
import { fakeStatus } from "../../api/fake/album";
import { defaultSettings } from "../../api/fake/app";
import { fakePlan } from "../../api/fake/edit";
import { fakeDetail } from "../../api/fake/photo";
import { createQueryFake, type FakePhoto } from "../../api/fake/query";
import type { EditPlan } from "../../api/bindings/EditPlan";
import type { PhotoEdit } from "../../api/bindings/PhotoEdit";
import { useToasts } from "../../controls/toastQueue";
import { useAlbumStore } from "../album";
import { Review } from "../album/Review";
import { useSettingsStore } from "../app";
import { resetGrid, useGridStore } from "../grid";
import { resetFlags } from "../organise";
import { resetImageCache, type Load } from "../preview";
import { openViewer, resetViewer, useViewerStore } from "../viewer/store";
import { useBeforeStore } from "./before";
import { IDENTITY, isEditing, resetEditMode, sameEdit, useEditStore } from "./mode";
import { resetTurns } from "./turn";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

let fake: FakeApi;
const grid = () => useGridStore.getState();
const initialAlbum = useAlbumStore.getState();

function photos(): FakePhoto[] {
  return [
    { id: 1, rel_path: "day/p1.jpg", width: 4032, height: 3024 },
    { id: 2, rel_path: "day/p2.jpg", width: 4032, height: 3024 },
    { id: 3, rel_path: "day/p3.mp4", width: 1920, height: 1080, kind: "video", duration_ms: 4000 },
  ];
}

/** Holds each `edit_plan` call until the test answers it. */
let heldPlans: { resolve: (p: EditPlan) => void; edit: PhotoEdit }[] | null = null;

function setup(overrides: Parameters<typeof createFakeApi>[0] = {}) {
  const album = createQueryFake(photos());
  fake = createFakeApi({
    ...album.handlers,
    photo_detail: ({ id }) => fakeDetail(id, { file_name: `p${id}.jpg` }),
    edit_plan: ({ edit }) => {
      const plan = fakePlan(4032, 3024, edit.rotate, { key: `k${edit.rotate}-${edit.straighten}` });
      if (heldPlans === null) return plan;
      return new Promise<EditPlan>((resolve) => heldPlans!.push({ resolve: () => resolve(plan), edit }));
    },
    ...overrides,
  });
  setApi(fake);
}

const noLoad = (): Load => ({ done: new Promise<void>(() => {}), cancel: () => {} });
const calls = (command: string) => fake.calls.filter((c) => c.command === command).map((c) => c.args);
const sets = () => calls("edit_set") as { photo_id: number; edit: PhotoEdit | null }[];

async function show(id = 1) {
  render(<Review busy={() => false} />);
  await waitFor(() => expect(screen.getAllByRole("gridcell", { hidden: true }).length).toBeGreaterThan(0));
  act(() => grid().setSelection({ current: { id, index: id - 1 }, anchor: { id, index: id - 1 }, selection: [id] }));
}

/** Opens edit mode with E and waits for the stage's first plan. */
async function edit(id = 1) {
  await show(id);
  fireEvent.keyDown(document.body, { key: "e" });
  await screen.findByRole("region", { name: "Edit photo" });
  await waitFor(() => expect(useEditStore.getState().plan).not.toBeNull());
}

const slider = (name: string) => screen.getByRole("slider", { name }) as HTMLInputElement;

beforeEach(() => {
  resetGrid();
  resetViewer();
  resetFlags();
  resetTurns();
  resetEditMode();
  heldPlans = null;
  resetImageCache(noLoad);
  useAlbumStore.setState(initialAlbum, true);
  useSettingsStore.setState({ settings: null, error: null });
  useToasts.setState({ toasts: [] });
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 800 });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 600 });
  setup();
});

afterEach(() => {
  resetEditMode();
  resetGrid();
  resetViewer();
  vi.unstubAllGlobals();
  delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
  delete (HTMLElement.prototype as { clientHeight?: number }).clientHeight;
});

describe("Opening edit mode", () => {
  it("E opens it on the current photo, from its stored edit, with the whole-frame plan", async () => {
    const stored = { ...IDENTITY, rotate: 90 as const };
    setup({ photo_detail: ({ id }) => fakeDetail(id, { edit: stored }) });
    await edit(2);
    expect(useEditStore.getState()).toMatchObject({ photoId: 2, draft: stored, aspect: "free", swapped: false });
    expect(calls("edit_plan")[0]).toEqual({ photo_id: 2, edit: stored, whole: true });
    // The stage draws the plan with the crop box over it; the caption has no action buttons.
    expect(document.querySelector(".ow-edit__frame .ow-edited")).not.toBeNull();
    expect(screen.getAllByRole("img", { name: /^Resize from/ })).toHaveLength(8);
    expect(screen.queryByRole("button", { name: "Edit" })).toBeNull();
  });

  it("the caption's Edit button and the menu's Edit item open it too", async () => {
    await show(1);
    fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    await screen.findByRole("region", { name: "Edit photo" });
    expect(isEditing()).toBe(true);
  });

  it("is not offered for a video", async () => {
    await show(3);
    fireEvent.keyDown(document.body, { key: "e" });
    await new Promise((r) => setTimeout(r, 0));
    expect(isEditing()).toBe(false);
    fireEvent.contextMenu(screen.getAllByRole("gridcell")[2]!.querySelector(".ow-tile__hit") ?? screen.getAllByRole("gridcell")[2]!);
    const item = await screen.findByRole("menuitem", { name: /Edit/ });
    expect(item).toHaveAttribute("aria-disabled", "true");
  });

  it("the viewer cannot open over it, and review keys do nothing", async () => {
    await edit(1);
    act(() => openViewer({ id: 1, index: 0 }));
    expect(useViewerStore.getState().open).toBe(false);
    fireEvent.keyDown(document.body, { key: "f" });
    fireEvent.keyDown(document.body, { key: "ArrowRight" });
    await new Promise((r) => setTimeout(r, 0));
    expect(calls("photo_set_flags")).toHaveLength(0);
    expect(grid().current?.id).toBe(1);
  });
});

describe("The toolbar", () => {
  it("dragging a slider asks for a plan with at most one call in flight", async () => {
    await edit(1);
    heldPlans = [];
    const before = calls("edit_plan").length;
    fireEvent.change(slider("Straighten"), { target: { value: "2" } });
    fireEvent.change(slider("Straighten"), { target: { value: "3" } });
    fireEvent.change(slider("Straighten"), { target: { value: "4.5" } });
    expect(calls("edit_plan").length - before).toBe(1);
    await act(async () => heldPlans!.shift()!.resolve(fakePlan()));
    // Only the newest draft is asked for next.
    await waitFor(() => expect(calls("edit_plan").length - before).toBe(2));
    expect((calls("edit_plan").at(-1) as { edit: PhotoEdit }).edit.straighten).toBe(4.5);
    await act(async () => heldPlans!.shift()!.resolve(fakePlan()));
    expect(screen.getByText("+4.5°")).toBeInTheDocument();
  });

  it("a double-click resets a slider to 0", async () => {
    await edit(1);
    fireEvent.change(slider("Brightness"), { target: { value: "30" } });
    expect(useEditStore.getState().draft.colour.brightness).toBe(30);
    fireEvent.doubleClick(slider("Brightness"));
    expect(useEditStore.getState().draft.colour.brightness).toBe(0);
  });

  it("Auto fills the light and colour sliders and keeps the geometry", async () => {
    await edit(1);
    fireEvent.change(slider("Straighten"), { target: { value: "-3" } });
    fireEvent.change(slider("Brightness"), { target: { value: "30" } });
    fireEvent.click(screen.getByRole("button", { name: "Auto" }));
    await waitFor(() => expect(slider("Exposure").value).toBe("12"));
    const draft = useEditStore.getState().draft;
    expect(draft.colour).toEqual({ brightness: 0, contrast: 0, saturation: 0, warmth: -5, tint: 3, mono: "off" });
    expect(draft.tone).toMatchObject({ exposure: 12, shadows: 8, whites: 10, blacks: -6, highlights: 0 });
    expect(draft.straighten).toBe(-3);
    expect(slider("Brightness").value).toBe("0");
    expect(slider("Tint").value).toBe("3");
  });

  it("Auto keeps mono and the curve", async () => {
    await edit(1);
    fireEvent.click(screen.getByRole("radio", { name: "Sepia" }));
    act(() =>
      useEditStore.setState((s) => ({ draft: { ...s.draft, tone: { ...s.draft.tone, curve: [[0.25, 0.4]] } } })),
    );
    fireEvent.click(screen.getByRole("button", { name: "Auto" }));
    await waitFor(() => expect(slider("Exposure").value).toBe("12"));
    const draft = useEditStore.getState().draft;
    expect(draft.colour).toMatchObject({ warmth: -5, tint: 3, mono: "sepia" });
    expect(draft.tone.curve).toEqual([[0.25, 0.4]]);
  });

  it("the light and colour sliders set the tone and colour steps", async () => {
    await edit(1);
    fireEvent.change(slider("Exposure"), { target: { value: "40" } });
    await waitFor(() => expect((calls("edit_plan").at(-1) as { edit: PhotoEdit }).edit.tone.exposure).toBe(40));
    for (const [label, field] of [
      ["Exposure", "exposure"],
      ["Highlights", "highlights"],
      ["Shadows", "shadows"],
      ["Whites", "whites"],
      ["Blacks", "blacks"],
    ] as const) {
      fireEvent.change(slider(label), { target: { value: "25" } });
      expect(useEditStore.getState().draft.tone[field]).toBe(25);
      fireEvent.doubleClick(slider(label));
      expect(useEditStore.getState().draft.tone[field]).toBe(0);
    }
    fireEvent.change(slider("Tint"), { target: { value: "-30" } });
    expect(useEditStore.getState().draft.colour.tint).toBe(-30);
    expect(screen.getByRole("radio", { name: "Colour" })).toBeChecked();
    fireEvent.click(screen.getByRole("radio", { name: "B&W" }));
    expect(useEditStore.getState().draft.colour.mono).toBe("bw");
    await waitFor(() => expect((calls("edit_plan").at(-1) as { edit: PhotoEdit }).edit.colour.mono).toBe("bw"));
    // Light comes first, in the owner's order.
    const light = within(screen.getByRole("group", { name: "Light" }));
    const labels = light.getAllByRole("slider").map((i) => (i as HTMLInputElement).labels?.[0]?.textContent);
    expect(labels).toEqual(["Exposure", "Contrast", "Highlights", "Shadows", "Whites", "Blacks", "Brightness"]);
  });

  it("a failed Auto says so and changes nothing", async () => {
    setup({ edit_auto: () => Promise.reject(appError("internal", "no thumbnail")) });
    await edit(1);
    fireEvent.click(screen.getByRole("button", { name: "Auto" }));
    await waitFor(() =>
      expect(useToasts.getState().toasts.map((t) => t.message)).toContain("Couldn't work out Auto for this photo."),
    );
    expect(useEditStore.getState().draft.colour).toEqual(IDENTITY.colour);
  });

  it("Reset gives identity, Free, not swapped", async () => {
    await edit(1);
    fireEvent.click(screen.getByRole("radio", { name: "3:2" }));
    fireEvent.change(slider("Warmth"), { target: { value: "20" } });
    fireEvent.click(screen.getByRole("button", { name: "Reset" }));
    expect(useEditStore.getState()).toMatchObject({ draft: IDENTITY, aspect: "free", swapped: false });
  });

  it("an aspect refits the crop, and Swap flips its shape", async () => {
    await edit(1);
    fireEvent.click(screen.getByRole("radio", { name: "Square" }));
    const square = useEditStore.getState().draft.crop;
    expect((square.w * 4032) / (square.h * 3024)).toBeCloseTo(1);
    expect(screen.getByRole("button", { name: "Swap portrait and landscape" })).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(screen.getByRole("radio", { name: "4:5" }));
    fireEvent.click(screen.getByRole("button", { name: "Swap portrait and landscape" }));
    const c = useEditStore.getState().draft.crop;
    expect((c.w * 4032) / (c.h * 3024)).toBeCloseTo(1.25);
  });

  it("dragging a corner handle resizes the crop", async () => {
    await edit(1);
    const handle = screen.getByRole("img", { name: "Resize from the bottom right" });
    fireEvent.pointerDown(handle, { button: 0, clientX: 500, clientY: 400 });
    fireEvent.pointerMove(handle, { clientX: 400, clientY: 300 });
    fireEvent.pointerUp(handle, {});
    const crop = useEditStore.getState().draft.crop;
    expect(crop.x).toBe(0);
    expect(crop.y).toBe(0);
    expect(crop.w).toBeLessThan(1);
    expect(crop.h).toBeLessThan(1);
  });
});

describe("Ending edit mode", () => {
  it("Enter is Done after a mouse click on Rotate", async () => {
    await edit(1);
    fireEvent.click(screen.getByRole("button", { name: "Rotate right" }), { detail: 1 });
    await waitFor(() => expect(useEditStore.getState().draft.rotate).toBe(90));
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Enter" });
    await waitFor(() => expect(sets()).toHaveLength(1));
    expect(sets()[0]).toEqual({ photo_id: 1, edit: { ...IDENTITY, rotate: 90 } });
    await waitFor(() => expect(isEditing()).toBe(false));
  });

  it("Esc with no changes cancels at once and sends nothing", async () => {
    await edit(1);
    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(isEditing()).toBe(false);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(sets()).toHaveLength(0);
  });

  it("Esc with changes asks first; Keep editing keeps the draft, Discard sends nothing (issue 278)", async () => {
    await edit(1);
    fireEvent.change(slider("Contrast"), { target: { value: "40" } });
    fireEvent.keyDown(document.body, { key: "Escape" });
    const ask = await screen.findByRole("dialog", { name: "Discard your changes to this photo?" });
    // Keep editing is the safe answer and has focus; Enter in the question is not Done.
    const keep = within(ask).getByRole("button", { name: "Keep editing" });
    await waitFor(() => expect(keep).toHaveFocus());
    fireEvent.click(keep);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(isEditing()).toBe(true);
    expect(useEditStore.getState().draft.colour.contrast).toBe(40);
    // Cancel asks too; Discard ends edit mode without storing anything.
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    const again = await screen.findByRole("dialog", { name: "Discard your changes to this photo?" });
    fireEvent.click(within(again).getByRole("button", { name: "Discard" }));
    expect(isEditing()).toBe(false);
    expect(sets()).toHaveLength(0);
  });

  it("changes put back by hand count as none (issue 278)", async () => {
    await edit(1);
    fireEvent.change(slider("Contrast"), { target: { value: "40" } });
    fireEvent.change(slider("Contrast"), { target: { value: "0" } });
    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(isEditing()).toBe(false);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("selecting another photo stores the draft", async () => {
    await edit(1);
    fireEvent.change(slider("Saturation"), { target: { value: "-20" } });
    act(() => grid().setSelection({ current: { id: 2, index: 1 }, anchor: { id: 2, index: 1 }, selection: [2] }));
    await waitFor(() => expect(sets()).toHaveLength(1));
    expect(sets()[0]!.edit!.colour.saturation).toBe(-20);
    await waitFor(() => expect(isEditing()).toBe(false));
  });

  it("a failed Done keeps edit mode open and says why", async () => {
    setup({ edit_set: () => Promise.reject(appError("internal", "disk full")) });
    await edit(1);
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    await waitFor(() =>
      expect(useToasts.getState().toasts.map((t) => t.message)).toContain("Couldn't keep the edit: disk full"),
    );
    expect(isEditing()).toBe(true);
  });

  it("closing the album ends edit mode as Done first", async () => {
    await edit(1);
    useAlbumStore.setState({ status: fakeStatus("C:/Photos") });
    await act(() => useAlbumStore.getState().close());
    expect(sets()).toHaveLength(1);
    expect(calls("album_close")).toHaveLength(1);
    expect(fake.calls.findIndex((c) => c.command === "edit_set")).toBeLessThan(
      fake.calls.findIndex((c) => c.command === "album_close"),
    );
  });
});

describe("The edit panel in the thumbnail panel's place (issue 264)", () => {
  const photosPanel = () => document.querySelector<HTMLElement>('[data-region="grid"]')!;
  const preview = () => document.querySelector<HTMLElement>('[data-region="preview"]')!;
  const tools = () => screen.queryByRole("toolbar", { name: "Edit tools" });

  it("at the left covers the thumbnails, keeps them mounted, and gives them back on Done", async () => {
    const narrow = { ...defaultSettings, "panel.grid_width": 250, "panel.details_shown": false };
    useSettingsStore.setState({ settings: narrow });
    await edit(1);
    // The controls sit in the thumbnail column; the preview holds only the stage.
    expect(photosPanel()).toContainElement(tools());
    expect(tools()).toHaveAttribute("aria-orientation", "vertical");
    expect(within(preview()).getByRole("region", { name: "Edit photo" })).toBeInTheDocument();
    expect(within(preview()).queryByRole("toolbar", { name: "Edit tools" })).toBeNull();
    expect(photosPanel()).toHaveClass("ow-review__photos--editing");
    // A narrow thumbnail column widens to 360 for the sliders; the stored width is kept.
    expect(photosPanel().style.width).toBe("360px");
    // The grid is still in the page under the panel, so the selection and its keys keep working.
    expect(photosPanel().querySelectorAll('[role="gridcell"]').length).toBeGreaterThan(0);
    // Its splitter goes while editing; the thumbnails' mode button stays (issue 278).
    expect(screen.queryByRole("separator", { name: "Resize thumbnail column" })).toBeNull();
    expect(screen.getByRole("button", { name: "Leave edit mode and show the thumbnails" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    await waitFor(() => expect(isEditing()).toBe(false));
    expect(tools()).toBeNull();
    expect(photosPanel()).not.toHaveClass("ow-review__photos--editing");
    expect(screen.getAllByRole("gridcell").length).toBeGreaterThan(0);
    expect(photosPanel().style.width).toBe("250px");
    expect(screen.getByRole("separator", { name: "Resize thumbnail column" })).toBeInTheDocument();
  });

  it("along the bottom lays the groups across and grows the strip to the edit height until Cancel", async () => {
    useSettingsStore.setState({ settings: { ...defaultSettings, "panel.grid_place": "bottom", "panel.strip_height": 150 } });
    await edit(1);
    expect(photosPanel()).toContainElement(tools());
    expect(tools()).toHaveClass("ow-edit-panel--across");
    expect(tools()).toHaveAttribute("aria-orientation", "horizontal");
    expect(photosPanel().style.height).toBe("300px");
    expect(screen.queryByRole("separator", { name: "Resize thumbnail strip" })).toBeNull();
    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(isEditing()).toBe(false);
    await waitFor(() => expect(photosPanel().style.height).toBe("150px"));
    expect(calls("app_settings_set")).toHaveLength(0);
  });

  it("hidden thumbnails show for the edit panel and hide again after, with no setting written", async () => {
    useSettingsStore.setState({ settings: { ...defaultSettings, "panel.grid_shown": false } });
    await edit(1);
    expect(photosPanel()).not.toHaveAttribute("hidden");
    expect(photosPanel()).toContainElement(tools());
    expect(screen.queryByRole("button", { name: "Show thumbnails" })).toBeNull();
    fireEvent.keyDown(document.body, { key: "Escape" });
    await waitFor(() => expect(photosPanel()).toHaveAttribute("hidden"));
    expect(screen.getByRole("button", { name: "Show thumbnails" })).toBeInTheDocument();
    expect(useSettingsStore.getState().settings?.["panel.grid_shown"]).toBe(false);
    expect(calls("app_settings_set")).toHaveLength(0);
  });

  it("the thumbnails' button leaves edit mode, asking first when there are changes (issue 278)", async () => {
    useSettingsStore.setState({ settings: { ...defaultSettings } });
    await edit(1);
    const leave = () => screen.getByRole("button", { name: "Leave edit mode and show the thumbnails" });
    fireEvent.click(leave());
    expect(isEditing()).toBe(false);
    expect(screen.getByRole("button", { name: "Thumbnails: left" })).toBeInTheDocument();
    expect(calls("app_settings_set")).toHaveLength(0);

    fireEvent.keyDown(document.body, { key: "e" });
    await screen.findByRole("region", { name: "Edit photo" });
    await waitFor(() => expect(useEditStore.getState().plan).not.toBeNull());
    fireEvent.change(slider("Contrast"), { target: { value: "40" } });
    fireEvent.click(leave());
    const ask = await screen.findByRole("dialog", { name: "Discard your changes to this photo?" });
    fireEvent.click(within(ask).getByRole("button", { name: "Discard" }));
    expect(isEditing()).toBe(false);
    expect(sets()).toHaveLength(0);
  });

  it("the thumbnails' button shows hidden thumbnails at the left once edit mode ends (issue 278)", async () => {
    useSettingsStore.setState({ settings: { ...defaultSettings, "panel.grid_shown": false } });
    await edit(1);
    fireEvent.click(screen.getByRole("button", { name: "Leave edit mode and show the thumbnails" }));
    expect(isEditing()).toBe(false);
    await waitFor(() =>
      expect(calls("app_settings_set")).toEqual([{ patch: { "panel.grid_place": "left", "panel.grid_shown": true } }]),
    );
  });

  it("covers the map too", async () => {
    useSettingsStore.setState({ settings: { ...defaultSettings } });
    await edit(1);
    act(() => useGridStore.setState({ query: { ...grid().query, view: "map" } }));
    expect(photosPanel()).toContainElement(tools());
    expect(photosPanel()).toHaveClass("ow-review__photos--editing");
  });
});

describe("Before and after", () => {
  it("Show original draws the original beside the edit, side by side in a landscape stage", async () => {
    await edit(1);
    const toggle = screen.getByRole("button", { name: "Show original" });
    expect(toggle).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(toggle, { detail: 1 });
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    const compare = document.querySelector(".ow-edit__stage .ow-edit__compare")!;
    expect(compare).not.toHaveClass("ow-edit__compare--stacked");
    const original = compare.querySelector<HTMLElement>('[data-half="original"]')!;
    const edited = compare.querySelector<HTMLElement>('[data-half="edited"]')!;
    expect(original).toHaveTextContent("Original");
    expect(original.querySelector(".ow-edit__original")).not.toBeNull();
    expect(edited.querySelector(".ow-edit__frame .ow-edited")).not.toBeNull();
    expect(within(edited).getByRole("group", { name: "Crop" })).toBeInTheDocument();
    // An 800 x 600 stage: two halves 24 px apart, each 24 px from the edge.
    expect(original.style.width).toBe("364px");
    expect(original.style.height).toBe("552px");
    // Focus goes back to the stage, so Enter still means Done.
    expect(document.activeElement).toHaveClass("ow-edit__stage");
    // It stays on while editing goes on, and a held Before shows the original alone.
    fireEvent.change(slider("Contrast"), { target: { value: "30" } });
    expect(document.querySelector(".ow-edit__compare")).not.toBeNull();
    fireEvent.keyDown(document.body, { key: "\\" });
    expect(document.querySelector(".ow-edit__compare")).toBeNull();
    expect(screen.queryByRole("group", { name: "Crop" })).toBeNull();
    fireEvent.keyUp(document.body, { key: "\\" });
    expect(document.querySelector(".ow-edit__compare")).not.toBeNull();
    // Turned off, the stage shows the edit alone.
    fireEvent.click(toggle, { detail: 1 });
    expect(document.querySelector(".ow-edit__compare")).toBeNull();
    expect(screen.getByRole("group", { name: "Crop" })).toBeInTheDocument();
  });

  it("Show original stacks the two in a portrait stage and is off when edit mode opens again", async () => {
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 600 });
    Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 900 });
    await edit(1);
    fireEvent.click(screen.getByRole("button", { name: "Show original" }));
    const compare = document.querySelector(".ow-edit__compare")!;
    expect(compare).toHaveClass("ow-edit__compare--stacked");
    const original = compare.querySelector<HTMLElement>('[data-half="original"]')!;
    expect(original.style.width).toBe("552px");
    expect(original.style.height).toBe("414px");
    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(isEditing()).toBe(false);
    fireEvent.keyDown(document.body, { key: "e" });
    await screen.findByRole("region", { name: "Edit photo" });
    await waitFor(() => expect(useEditStore.getState().plan).not.toBeNull());
    expect(screen.getByRole("button", { name: "Show original" })).toHaveAttribute("aria-pressed", "false");
    expect(document.querySelector(".ow-edit__compare")).toBeNull();
  });

  it("holding \\ in edit mode shows the plain picture captioned Original, without the crop box", async () => {
    await edit(1);
    fireEvent.change(slider("Brightness"), { target: { value: "10" } });
    const draft = useEditStore.getState().draft;
    const caption = () => document.querySelector(".ow-edit__stage .ow-zoom__original");
    fireEvent.keyDown(document.body, { key: "\\" });
    expect(caption()).toHaveTextContent("Original");
    expect(screen.queryByRole("group", { name: "Crop" })).toBeNull();
    fireEvent.keyUp(document.body, { key: "\\" });
    expect(caption()).toBeNull();
    expect(screen.getByRole("group", { name: "Crop" })).toBeInTheDocument();
    // A window blur restores the edit too; the draft is unchanged.
    fireEvent.keyDown(document.body, { key: "\\" });
    fireEvent.blur(window);
    expect(useBeforeStore.getState().held).toBe(false);
    expect(useEditStore.getState().draft).toEqual(draft);
  });

  it("in the preview, holding \\ draws the edited photo with no plan", async () => {
    setup({
      ...createQueryFake(
        photos().map((p) => (p.id === 1 ? { ...p, edit_plan: fakePlan(4032, 3024, 90, { key: "turned" }) } : p)),
      ).handlers,
    });
    await show(1);
    await waitFor(() => expect(document.querySelector('.ow-zoom__picture[data-edit-key="turned"]')).not.toBeNull());
    const preview = screen.getByRole("region", { name: "Preview" });
    expect(within(preview).getByRole("button", { name: "Before" })).toBeInTheDocument();
    fireEvent.keyDown(document.body, { key: "\\" });
    expect(document.querySelector(".ow-zoom__picture[data-edit-key]")).toBeNull();
    expect(within(preview).getByText("Original")).toBeInTheDocument();
    fireEvent.keyUp(document.body, { key: "\\" });
    expect(document.querySelector('.ow-zoom__picture[data-edit-key="turned"]')).not.toBeNull();
    // The Before button holds it with the pointer.
    const button = within(preview).getByRole("button", { name: "Before" });
    fireEvent.pointerDown(button, { button: 0 });
    expect(useBeforeStore.getState().held).toBe(true);
    fireEvent.pointerUp(button, {});
    expect(useBeforeStore.getState().held).toBe(false);
  });
});

describe("sameEdit (docs/06, Identity and equality)", () => {
  it("is within 1e-4 on every number, and exact on the turns, flip, mono and curve length", () => {
    const crop = { ...IDENTITY.crop, w: 0.5 };
    expect(sameEdit(IDENTITY, { ...IDENTITY, straighten: 0.00005 })).toBe(true);
    expect(sameEdit(IDENTITY, { ...IDENTITY, straighten: 0.001 })).toBe(false);
    expect(sameEdit(IDENTITY, { ...IDENTITY, crop })).toBe(false);
    expect(sameEdit(IDENTITY, { ...IDENTITY, rotate: 90 })).toBe(false);
    expect(sameEdit(IDENTITY, { ...IDENTITY, flip: true })).toBe(false);
    expect(sameEdit(IDENTITY, { ...IDENTITY, colour: { ...IDENTITY.colour, mono: "sepia" } })).toBe(false);
    expect(sameEdit(IDENTITY, { ...IDENTITY, tone: { ...IDENTITY.tone, curve: [[0.5, 0.5]] } })).toBe(false);
    const curved = { ...IDENTITY, tone: { ...IDENTITY.tone, curve: [[0.5, 0.5]] as [number, number][] } };
    expect(sameEdit(curved, { ...IDENTITY, tone: { ...IDENTITY.tone, curve: [[0.5, 0.50001]] } })).toBe(true);
    expect(sameEdit(curved, { ...IDENTITY, tone: { ...IDENTITY.tone, curve: [[0.5, 0.6]] } })).toBe(false);
  });
});
