// Edit presets (issue 255): edit mode's Presets section and the photo
// menu's Apply preset, against the fake backend.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setApi } from "../../api";
import { createFakeApi, type FakeApi } from "../../api/fake";
import { defaultSettings } from "../../api/fake/app";
import { FAKE_PRESETS, fakePlan } from "../../api/fake/edit";
import { fakeDetail } from "../../api/fake/photo";
import { createQueryFake, type FakePhoto } from "../../api/fake/query";
import type { EditPreset } from "../../api/bindings/EditPreset";
import type { PhotoEdit } from "../../api/bindings/PhotoEdit";
import type { Settings } from "../../api/bindings/Settings";
import { useToasts } from "../../controls/toastQueue";
import { useAlbumStore } from "../album";
import { Review } from "../album/Review";
import { useSettingsStore } from "../app";
import { resetGrid, useGridStore } from "../grid";
import { resetFlags } from "../organise";
import { resetImageCache, type Load } from "../preview";
import { resetViewer } from "../viewer/store";
import { IDENTITY, isEditing, resetEditMode, useEditStore } from "./mode";
import { resetPresets } from "./presets";
import { resetTurns } from "./turn";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

let fake: FakeApi;
let stored: Settings;
const grid = () => useGridStore.getState();
const initialAlbum = useAlbumStore.getState();

function photos(): FakePhoto[] {
  return [
    { id: 1, rel_path: "day/p1.jpg", width: 4032, height: 3024 },
    { id: 2, rel_path: "day/p2.jpg", width: 4032, height: 3024 },
    { id: 3, rel_path: "day/p3.mp4", width: 1920, height: 1080, kind: "video", duration_ms: 4000 },
  ];
}

const turned: PhotoEdit = { ...IDENTITY, rotate: 90, crop: { x: 0.1, y: 0.1, w: 0.5, h: 0.5 } };
const mine: EditPreset = { name: "Mine", colour: { ...IDENTITY.colour, warmth: -12 }, tone: { ...IDENTITY.tone, exposure: 5 } };

function setup(own: EditPreset[] = []) {
  const album = createQueryFake(photos());
  stored = { ...structuredClone(defaultSettings), "edit.presets": own };
  useSettingsStore.setState({ settings: stored, error: null });
  fake = createFakeApi({
    ...album.handlers,
    photo_detail: ({ id }) => fakeDetail(id, { file_name: `p${id}.jpg`, edit: id === 1 ? turned : null }),
    edit_plan: ({ edit }) => fakePlan(4032, 3024, edit.rotate, { key: `k${edit.rotate}` }),
    app_settings_set: ({ patch }) => {
      stored = { ...stored, ...patch } as Settings;
      return stored;
    },
  });
  setApi(fake);
}

const noLoad = (): Load => ({ done: new Promise<void>(() => {}), cancel: () => {} });
const calls = (command: string) => fake.calls.filter((c) => c.command === command).map((c) => c.args);
const ownNames = () => (useSettingsStore.getState().settings?.["edit.presets"] ?? []).map((p) => p.name);

async function show(id = 1) {
  render(<Review busy={() => false} />);
  await waitFor(() => expect(screen.getAllByRole("gridcell").length).toBeGreaterThan(0));
  act(() => grid().setSelection({ current: { id, index: id - 1 }, anchor: { id, index: id - 1 }, selection: [id] }));
}

async function edit(id = 1) {
  await show(id);
  fireEvent.keyDown(document.body, { key: "e" });
  await screen.findByRole("region", { name: "Edit photo" });
  await waitFor(() => expect(useEditStore.getState().plan).not.toBeNull());
}

const presets = () => screen.getByRole("group", { name: "Presets" });

beforeEach(() => {
  resetGrid();
  resetViewer();
  resetFlags();
  resetTurns();
  resetEditMode();
  resetPresets();
  resetImageCache(noLoad);
  useAlbumStore.setState(initialAlbum, true);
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

describe("The edit panel's sections (owner's feedback on 0.2.3, issue 278)", () => {
  const header = (name: string) => screen.getByRole("button", { name });

  it("names each section with a header that folds it; all but Levels and curve start open", async () => {
    await edit(1);
    const names = ["Presets", "Crop and turn", "Light", "Levels and curve", "Colour"];
    const tools = screen.getByRole("toolbar", { name: "Edit tools" });
    const headers = within(tools).getAllByRole("heading", { level: 3 }).map((h) => h.textContent);
    expect(headers).toEqual(names);
    expect(names.map((n) => header(n).getAttribute("aria-expanded"))).toEqual(["true", "true", "true", "false", "true"]);
    // The action buttons come after every section.
    const last = tools.lastElementChild!;
    expect(within(last as HTMLElement).getByRole("button", { name: "Done" })).toBeInTheDocument();
  });

  it("folding a section hides its controls and keeps the state in the sections setting", async () => {
    await edit(1);
    expect(screen.getByRole("slider", { name: "Exposure" })).toBeInTheDocument();
    fireEvent.click(header("Light"));
    expect(header("Light")).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("slider", { name: "Exposure" })).toBeNull();
    await waitFor(() => expect(calls("app_settings_set")).toContainEqual({ patch: { sections: { "edit.light": false } } }));
    fireEvent.click(header("Crop and turn"));
    expect(screen.queryByRole("slider", { name: "Straighten" })).toBeNull();
    await waitFor(() =>
      expect(useSettingsStore.getState().settings?.sections).toEqual({ "edit.light": false, "edit.crop": false }),
    );
  });

  it("a folded section stays folded the next time edit mode opens", async () => {
    stored = { ...stored, sections: { "edit.presets": false, "edit.colour": false } };
    useSettingsStore.setState({ settings: stored });
    await edit(1);
    expect(header("Presets")).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("group", { name: "Presets" })).toBeNull();
    expect(calls("edit_preset_plans")).toHaveLength(0);
    expect(screen.queryByRole("slider", { name: "Warmth" })).toBeNull();
    expect(screen.getByRole("slider", { name: "Exposure" })).toBeInTheDocument();
  });

  it("puts each slider on its own line in the label, track and value columns", async () => {
    await edit(1);
    const light = screen.getByRole("group", { name: "Light" });
    expect(light).toHaveClass("ow-edit__sliders");
    const lines = light.querySelectorAll(".ow-edit__slider");
    expect(lines).toHaveLength(7);
    lines.forEach((line) => expect(line.querySelector(".ow-slider__label")).not.toBeNull());
  });
});

describe("The preset swatches (issue 278)", () => {
  it("are as wide as the grid's thumbnails and draw the small thumbnail up to 160 px", async () => {
    useSettingsStore.setState({ settings: { ...stored, thumb_size: 128 } });
    await edit(1);
    await waitFor(() => expect(presets().querySelectorAll(".ow-edited")).toHaveLength(2));
    const picture = presets().querySelector<HTMLElement>(".ow-presets__picture")!;
    expect(picture.style.width).toBe("128px");
    expect(picture.style.height).toBe("96px");
    expect(presets().querySelector("img")!.getAttribute("src")).toMatch(/\/s$/);
  });

  it("draw the medium thumbnail above 160 px", async () => {
    useSettingsStore.setState({ settings: { ...stored, thumb_size: 240 } });
    await edit(1);
    await waitFor(() => expect(presets().querySelectorAll(".ow-edited")).toHaveLength(2));
    expect(presets().querySelector<HTMLElement>(".ow-presets__picture")!.style.width).toBe("240px");
    expect(presets().querySelector("img")!.getAttribute("src")).toMatch(/\/m$/);
  });

  it("puts Save as preset… on its own line under the swatches", async () => {
    await edit(1);
    const save = within(presets()).getByRole("button", { name: "Save as preset…" });
    expect(presets().querySelector(".ow-presets__list")!.contains(save)).toBe(false);
    expect(save.closest(".ow-presets__save")).not.toBeNull();
  });
});

describe("edit mode's Presets section", () => {
  it("shows the built-in presets, then the owner's, each drawn through its own plan", async () => {
    setup([mine]);
    await edit(1);
    const swatches = await within(presets()).findAllByRole("button", { name: /^Apply / });
    expect(swatches.map((b) => b.getAttribute("aria-label"))).toEqual(["Apply Warm", "Apply B&W", "Apply Mine"]);
    await waitFor(() => expect(presets().querySelectorAll(".ow-edited")).toHaveLength(3));
    expect(calls("edit_preset_plans")).toEqual([
      { photo_id: 1, looks: [...FAKE_PRESETS, mine].map((p) => ({ colour: p.colour, tone: p.tone })) },
    ]);
  });

  it("a click sets the draft's colour and tone and keeps its geometry; Cancel keeps the stored edit", async () => {
    await edit(1);
    fireEvent.click(await within(presets()).findByRole("button", { name: "Apply B&W" }));
    const draft = useEditStore.getState().draft;
    expect(draft.colour).toEqual(FAKE_PRESETS[1]!.colour);
    expect(draft.tone).toEqual(FAKE_PRESETS[1]!.tone);
    expect({ rotate: draft.rotate, crop: draft.crop }).toEqual({ rotate: 90, crop: turned.crop });
    expect((screen.getByRole("slider", { name: "Contrast" }) as HTMLInputElement).value).toBe("15");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    const ask = await screen.findByRole("dialog", { name: "Discard your changes to this photo?" });
    fireEvent.click(within(ask).getByRole("button", { name: "Discard" }));
    expect(isEditing()).toBe(false);
    expect(calls("edit_set")).toEqual([]);
  });

  it("Save as preset… keeps the draft's colour and tone under a name; Enter saves without ending edit mode", async () => {
    await edit(1);
    fireEvent.click(await within(presets()).findByRole("button", { name: "Apply Warm" }));
    fireEvent.click(screen.getByRole("button", { name: "Save as preset…" }));
    const dialog = await screen.findByRole("dialog", { name: "Save as preset" });
    const field = within(dialog).getByRole("textbox", { name: "Name" });
    fireEvent.change(field, { target: { value: "  [Sunny]  " } });
    fireEvent.keyDown(field, { key: "[" });
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(isEditing()).toBe(true);
    expect(calls("edit_set")).toEqual([]);
    expect(calls("edit_transform")).toEqual([]);
    expect(calls("app_settings_set")).toEqual([
      { patch: { "edit.presets": [{ name: "[Sunny]", colour: FAKE_PRESETS[0]!.colour, tone: FAKE_PRESETS[0]!.tone }] } },
    ]);
    expect(await within(presets()).findByRole("button", { name: "Apply [Sunny]" })).toBeInTheDocument();
  });

  it("Esc in the name field closes only the dialog", async () => {
    await edit(1);
    fireEvent.click(screen.getByRole("button", { name: "Save as preset…" }));
    const dialog = await screen.findByRole("dialog", { name: "Save as preset" });
    const field = within(dialog).getByRole("textbox", { name: "Name" });
    expect(document.activeElement).toBe(field);
    fireEvent.keyDown(field, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(isEditing()).toBe(true);
    expect(calls("app_settings_set")).toEqual([]);
  });

  it("an empty name is refused, and a name in use asks to replace that preset", async () => {
    setup([mine]);
    await edit(1);
    fireEvent.click(await within(presets()).findByRole("button", { name: "Apply Warm" }));
    fireEvent.click(screen.getByRole("button", { name: "Save as preset…" }));
    let dialog = await screen.findByRole("dialog", { name: "Save as preset" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    expect(await within(dialog).findByText("Type a name")).toBeInTheDocument();
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Name" }), { target: { value: "mine" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    dialog = await screen.findByRole("dialog", { name: "Save as preset" });
    expect(await within(dialog).findByText("A preset called Mine already exists. Replace it?")).toBeInTheDocument();
    expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(calls("app_settings_set")).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Replace" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(ownNames()).toEqual(["mine"]);
    expect(useSettingsStore.getState().settings?.["edit.presets"][0]?.colour).toEqual(FAKE_PRESETS[0]!.colour);
    dialog = screen.getByRole("region", { name: "Edit photo" });
    expect(dialog).toBeInTheDocument();
  });

  it("the owner's presets can be renamed and deleted from their menu", async () => {
    setup([mine, { ...mine, name: "Other" }]);
    await edit(1);
    fireEvent.click(await within(presets()).findByRole("button", { name: "More for Mine" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Rename…" }));
    const dialog = await screen.findByRole("dialog", { name: "Rename preset" });
    const field = within(dialog).getByRole("textbox", { name: "Name" });
    expect(field).toHaveValue("Mine");
    fireEvent.change(field, { target: { value: "Cold" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Rename" }));
    await waitFor(() => expect(ownNames()).toEqual(["Cold", "Other"]));

    fireEvent.click(await within(presets()).findByRole("button", { name: "More for Other" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Delete" }));
    await waitFor(() => expect(ownNames()).toEqual(["Cold"]));
    expect(useToasts.getState().toasts.map((t) => t.message)).toContain("Deleted the preset Other");
    expect(isEditing()).toBe(true);
  });
});

describe("the photo menu's Apply preset", () => {
  const tile = (i: number) => {
    const cell = screen.getAllByRole("gridcell")[i]!;
    return cell.querySelector(".ow-tile__hit") ?? cell;
  };

  it("applies a preset to the selection in one call", async () => {
    setup([mine]);
    await show(1);
    act(() => grid().setSelection({ current: { id: 1, index: 0 }, anchor: { id: 1, index: 0 }, selection: [1, 2] }));
    fireEvent.contextMenu(tile(0), { clientX: 10, clientY: 10 });
    const item = await screen.findByRole("menuitem", { name: /^Apply preset/ });
    await waitFor(() => expect(item).not.toHaveAttribute("aria-disabled"));
    fireEvent.click(item);
    const sub = await screen.findByRole("menu", { name: "Apply preset" });
    expect(within(sub).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Warm", "B&W", "Mine"]);
    fireEvent.click(within(sub).getByRole("menuitem", { name: "Mine" }));
    await waitFor(() =>
      expect(calls("edit_apply_preset")).toEqual([{ photo_ids: [1, 2], look: { colour: mine.colour, tone: mine.tone } }]),
    );
  });

  it("is disabled for a video, as Rotate is", async () => {
    await show(3);
    fireEvent.contextMenu(tile(2), { clientX: 10, clientY: 10 });
    const item = await screen.findByRole("menuitem", { name: /^Apply preset/ });
    expect(item).toHaveAttribute("aria-disabled", "true");
  });
});
