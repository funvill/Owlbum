import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setApi } from "../../api";
import type { SavedCopies } from "../../api/bindings/SavedCopies";
import { createFakeApi, type FakeApi } from "../../api/fake";
import { defaultSettings } from "../../api/fake/app";
import { fakePlan } from "../../api/fake/edit";
import { fakeDetail } from "../../api/fake/photo";
import { createQueryFake, type FakePhoto } from "../../api/fake/query";
import { useToasts } from "../../controls/toastQueue";
import { useAlbumStore } from "../album";
import { resetAlbumSession } from "../album/session";
import { Review } from "../album/Review";
import { useSettingsStore } from "../app";
import { resetGrid, useGridStore } from "../grid";
import { resetImageCache, type Load } from "../preview";
import { resetViewer } from "../viewer/store";
import { resetSaves } from "../edit/save";
import { COPY_DEFAULTS, CopiesBar, SaveCopiesDialog, copiesToast, resetCopies, useCopiesStore } from "./SaveCopies";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

let fake: FakeApi;
const initialAlbum = useAlbumStore.getState();
const noLoad = (): Load => ({ done: new Promise<void>(() => {}), cancel: () => {} });

/** Photo 1 has an edit; photo 2 has none. */
const photos: FakePhoto[] = [
  { id: 1, rel_path: "day/p1.jpg", width: 4000, height: 2000, edit_plan: fakePlan(4000, 2000) },
  { id: 2, rel_path: "day/p2.jpg", width: 4000, height: 2000 },
];

function setup(remembered: Partial<typeof COPY_DEFAULTS> = {}, overrides: Parameters<typeof createFakeApi>[0] = {}) {
  const album = createQueryFake(photos);
  const settings = { ...defaultSettings, save_copies: { ...COPY_DEFAULTS, ...remembered } };
  fake = createFakeApi({
    ...album.handlers,
    photo_detail: ({ id }) => fakeDetail(id, { file_name: `p${id}.jpg` }),
    app_settings_get: () => settings,
    ...overrides,
  });
  setApi(fake);
  useSettingsStore.setState({ settings, error: null });
}

async function show(id: number, also: number[] = []) {
  render(
    <>
      <Review busy={() => false} />
      <SaveCopiesDialog />
      <CopiesBar />
    </>,
  );
  await waitFor(() => expect(screen.getAllByRole("gridcell").length).toBeGreaterThan(0));
  act(() =>
    useGridStore.getState().setSelection({
      current: { id, index: id - 1 },
      anchor: { id, index: id - 1 },
      selection: [id, ...also],
    }),
  );
}

const tile = (index: number) => document.querySelector<HTMLElement>(`[role="gridcell"][data-index="${index}"]`)!;
const callsOf = (command: string) => fake.calls.filter((c) => c.command === command).map((c) => c.args);
const toasts = () => useToasts.getState().toasts;

async function openDialog(index: number) {
  fireEvent.contextMenu(tile(index), { clientX: 10, clientY: 10 });
  fireEvent.click(await screen.findByRole("menuitem", { name: /Save as/ }));
  return screen.findByRole("dialog");
}

beforeEach(() => {
  resetGrid();
  resetViewer();
  resetSaves();
  resetCopies();
  resetImageCache(noLoad);
  useToasts.setState({ toasts: [] });
  useAlbumStore.setState(initialAlbum, true);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 1000 });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 800 });
});

afterEach(() => {
  resetGrid();
  resetViewer();
  resetCopies();
  resetAlbumSession();
  vi.unstubAllGlobals();
  delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
  delete (HTMLElement.prototype as { clientHeight?: number }).clientHeight;
});

describe("Save as… in the photo menu", () => {
  it("is offered for one photo without an edit, and names it in the title", async () => {
    setup();
    await show(2);
    const dialog = await openDialog(1);
    expect(within(dialog).getByRole("heading")).toHaveTextContent("Save a copy of p2.jpg");
  });

  it("acts on every selected photo", async () => {
    setup({ folder: "D:/Out" });
    await show(1, [2]);
    const dialog = await openDialog(0);
    expect(within(dialog).getByRole("heading")).toHaveTextContent("Save copies of 2 photos");
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(callsOf("file_save_copies")).toHaveLength(1));
    expect(callsOf("file_save_copies")[0]).toMatchObject({ photo_ids: [1, 2] });
  });
});

describe("the Save as… dialog", () => {
  it("needs a folder, which Choose… picks", async () => {
    setup({}, { file_copies_pick_folder: () => "C:/Users/me/iNaturalist" });
    await show(2);
    const dialog = await openDialog(1);
    const save = within(dialog).getByRole("button", { name: "Save" });
    expect(save).toHaveAttribute("aria-disabled", "true");
    expect(within(dialog).getByText("No folder chosen")).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: /Choose/ }));
    await waitFor(() => expect(within(dialog).getByTestId("copies-folder")).toHaveTextContent("C:/Users/me/iNaturalist"));
    expect(callsOf("file_copies_pick_folder")).toEqual([{ start: null }]);
    // The button is drawn afresh without its tooltip once it can be used.
    expect(within(dialog).getByRole("button", { name: "Save" })).not.toHaveAttribute("aria-disabled");
  });

  it("shows the changed-copy options, sends them and remembers them", async () => {
    setup({ folder: "D:/Out" });
    await show(2);
    const dialog = await openDialog(1);
    expect(within(dialog).getByRole("checkbox", { name: /Make them smaller/ })).toBeDisabled();
    fireEvent.click(within(dialog).getByRole("radio", { name: /Changed copies/ }));
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /Make them smaller/ }));
    fireEvent.change(within(dialog).getByRole("spinbutton", { name: /Longest side/ }), { target: { value: "3000" } });
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /Keep each file under/ }));
    fireEvent.click(within(dialog).getByRole("radio", { name: /Remove location only/ }));
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Format" }), { target: { value: "jpeg" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));

    const options = {
      ...COPY_DEFAULTS,
      folder: "D:/Out",
      mode: "changed",
      resize: true,
      long_edge: 3000,
      limit: true,
      max_mb: 20,
      format: "jpeg",
      metadata: "no_location",
    };
    await waitFor(() => expect(callsOf("file_save_copies")).toEqual([{ photo_ids: [2], options }]));
    expect(callsOf("app_settings_set")).toEqual([{ patch: { save_copies: options } }]);
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(toasts().map((t) => t.message)).toContain("Saved 1 copy"));
  });

  it("checks before saving, and Save anyway or Back decide (issue 315)", async () => {
    const found = {
      no_keyword: ["snake.jpg"],
      no_date: ["moon.jpg"],
      small: [{ name: "bear.jpg", width: 1616, height: 1080 }],
      parts: [],
    };
    setup({ folder: "D:/Out", mode: "changed", resize: true, long_edge: 2560 }, { file_copies_check: () => found });
    await show(2);
    let dialog = await openDialog(1);
    // No check is asked for until a choice wants one.
    expect(within(dialog).getByRole("checkbox", { name: /no date or smaller/ })).not.toBeChecked();
    fireEvent.change(within(dialog).getByRole("textbox", { name: /needs one of these keywords/ }), {
      target: { value: "birds,  Sky ,birds" },
    });
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /no date or smaller/ }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));

    const panel = await screen.findByTestId("copies-check");
    const sent = callsOf("file_copies_check")[0] as { options: typeof COPY_DEFAULTS };
    expect(sent.options.need_keywords).toEqual(["birds", "Sky"]);
    expect(sent.options.check).toBe(true);
    expect(panel).toHaveTextContent("None of your keywords: 1 photo");
    expect(panel).toHaveTextContent("snake.jpg");
    expect(panel).toHaveTextContent("No date: 1 photo");
    expect(panel).toHaveTextContent("Smaller than 2,560 px: 1 photo");
    expect(panel).toHaveTextContent("bear.jpg (1,616 × 1,080)");
    expect(panel).not.toHaveTextContent("Unfinished copies");
    expect(callsOf("file_save_copies")).toEqual([]);

    // Back shows the choices again, as they were.
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("textbox", { name: /needs one of these keywords/ })).toHaveValue("birds,  Sky ,birds");
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await screen.findByTestId("copies-check");
    fireEvent.click(screen.getByRole("button", { name: "Save anyway" }));
    await waitFor(() => expect(callsOf("file_save_copies")).toHaveLength(1));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("saves at once when the check finds nothing, and asks for none with exact copies", async () => {
    setup({ folder: "D:/Out", mode: "changed", check: true });
    await show(2);
    let dialog = await openDialog(1);
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(callsOf("file_save_copies")).toHaveLength(1));
    expect(callsOf("file_copies_check")).toHaveLength(1);
    await waitFor(() => expect(useCopiesStore.getState().running).toBeNull());

    dialog = await openDialog(1);
    fireEvent.click(within(dialog).getByRole("radio", { name: /Original files/ }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(callsOf("file_save_copies")).toHaveLength(2));
    expect(callsOf("file_copies_check")).toHaveLength(1);
  });

  it("opens with the remembered choices", async () => {
    setup({ folder: "D:/Out", mode: "changed", resize: true, long_edge: 1600, metadata: "none", edits: false });
    await show(1);
    const dialog = await openDialog(0);
    expect(within(dialog).getByTestId("copies-folder")).toHaveTextContent("D:/Out");
    expect(within(dialog).getByRole("radio", { name: /Changed copies/ })).toBeChecked();
    expect(within(dialog).getByRole("checkbox", { name: /Apply my edits/ })).not.toBeChecked();
    expect(within(dialog).getByRole("spinbutton", { name: /Longest side/ })).toHaveValue(1600);
    expect(within(dialog).getByRole("radio", { name: /Remove all/ })).toBeChecked();
  });

  it("opens on a preset's choices as they are now, not as remembered with its name", async () => {
    // Remembered by 0.2.12: the Website gallery then kept keywords, and had
    // no list of the copies and no check.
    setup({
      folder: "D:/Old",
      preset: "Website gallery",
      mode: "changed",
      format: "webp",
      album: { ...COPY_DEFAULTS.album, keywords: true },
      manifest: false,
      check: false,
    });
    await show(1);
    const dialog = await openDialog(0);
    const preset = within(dialog).getByRole("combobox", { name: "Preset" });
    await waitFor(() => expect(within(dialog).getByRole("checkbox", { name: /^Keywords/ })).not.toBeChecked());
    expect(preset).toHaveValue("Website gallery");
    expect(within(dialog).queryByText(/Changed from/)).not.toBeInTheDocument();
    expect(within(dialog).getByRole("checkbox", { name: /Write a list of the copies/ })).toBeChecked();
    expect(within(dialog).getByRole("checkbox", { name: /no date or smaller/ })).toBeChecked();
    // The folder shown is kept.
    expect(within(dialog).getByTestId("copies-folder")).toHaveTextContent("D:/Old");
  });

  it("refuses a quality out of range", async () => {
    setup({ folder: "D:/Out", mode: "changed" });
    await show(2);
    const dialog = await openDialog(1);
    fireEvent.change(within(dialog).getByRole("spinbutton", { name: /^Quality/ }), { target: { value: "20" } });
    expect(within(dialog).getAllByText("A whole number from 50 to 100").length).toBeGreaterThan(0);
    expect(within(dialog).getByRole("button", { name: "Save" })).toHaveAttribute("aria-disabled", "true");
    // PNG writes no JPEG: the quality is hidden and no longer checked.
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Format" }), { target: { value: "png" } });
    expect(within(dialog).queryByRole("spinbutton", { name: /^Quality/ })).toBeNull();
    expect(within(dialog).getByRole("button", { name: "Save" })).not.toHaveAttribute("aria-disabled");
  });

  it("greys out what does not apply to original files, and says why", async () => {
    setup({ folder: "D:/Out" });
    await show(2);
    const dialog = await openDialog(1);
    const why = "Original files are copied exactly. Choose Changed copies to change them.";
    for (const name of ["Size", "Metadata from the file"]) {
      const section = within(dialog).getByRole("group", { name });
      expect(section).toBeDisabled();
      expect(section).toHaveAccessibleDescription(why);
    }
    expect(within(dialog).getByRole("checkbox", { name: /Apply my edits/ })).toBeDisabled();
    expect(within(dialog).getByRole("radio", { name: /Remove all/ })).toBeDisabled();
    expect(within(dialog).queryByRole("spinbutton", { name: /^Quality/ })).toBeNull();
    expect(within(dialog).getByTestId("copies-summary")).toHaveTextContent("1 exact copy");

    fireEvent.click(within(dialog).getByRole("radio", { name: /Changed copies/ }));
    expect(within(dialog).getByRole("group", { name: "Size" })).toBeEnabled();
    expect(within(dialog).getByRole("checkbox", { name: /Apply my edits/ })).toBeEnabled();
  });

  it("choosing a format makes changed copies in it, and the summary says what is written", async () => {
    setup({ folder: "D:/Out" });
    await show(1, [2]);
    const dialog = await openDialog(0);
    expect(within(dialog).getByRole("combobox", { name: "Format" })).toBeEnabled();
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Format" }), { target: { value: "png" } });
    expect(within(dialog).getByRole("radio", { name: /Changed copies/ })).toBeChecked();
    expect(within(dialog).getByRole("group", { name: "Format and quality" })).toHaveAccessibleDescription(
      "Lossless. Keeps transparency, and 16-bit colour unless the picture is made smaller.",
    );
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /Make them smaller/ }));
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /Keep each file under/ }));
    // The size limit says how PNG meets it.
    expect(within(dialog).getByRole("checkbox", { name: /Keep each file under/ })).toHaveAccessibleDescription(
      "Makes the picture smaller until it fits.",
    );
    fireEvent.click(within(dialog).getByRole("radio", { name: /Remove location only/ }));
    expect(within(dialog).getByTestId("copies-summary")).toHaveTextContent(
      "2 photos → PNG, longest side 2,048 px, under 20 MB, location removed, with album info",
    );
    expect(within(dialog).getByRole("group", { name: "Size" })).toHaveAccessibleDescription("longest side 2,048 px, under 20 MB");
    expect(within(dialog).getByRole("button", { name: "Save" })).toHaveAccessibleDescription(
      "2 photos → PNG, longest side 2,048 px, under 20 MB, location removed, with album info",
    );
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(callsOf("file_save_copies")).toHaveLength(1));
    expect(callsOf("file_save_copies")[0]).toMatchObject({
      options: { mode: "changed", format: "png", resize: true, limit: true, metadata: "no_location" },
    });
  });

  it("chooses the album info a copy carries, and a file beside each copy", async () => {
    setup({ folder: "D:/Out", mode: "changed" });
    await show(2);
    const dialog = await openDialog(1);
    const box = (name: RegExp) => within(dialog).getByRole("checkbox", { name });
    for (const name of [/Title, notes and your fields/, /^Place/, /^People/, /Keywords and species/, /Description text/]) {
      expect(box(name)).toBeChecked();
    }
    expect(box(/Also write a \.xmp file/)).not.toBeChecked();
    expect(within(dialog).getByTestId("copies-summary")).toHaveTextContent("with album info");

    // With the location removed, the place is left out and says why.
    fireEvent.click(within(dialog).getByRole("radio", { name: /Remove location only/ }));
    expect(box(/^Place/)).toBeDisabled();
    expect(box(/^Place/)).not.toBeChecked();
    expect(box(/^Place/)).toHaveAccessibleDescription("Left out: the location is removed.");

    fireEvent.click(box(/^People/));
    fireEvent.click(box(/Also write a \.xmp file/));
    expect(within(dialog).getByTestId("copies-summary")).toHaveTextContent(
      "1 photo → their own format, location removed, with album info, .xmp files beside them",
    );
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(callsOf("file_save_copies")).toHaveLength(1));
    expect(callsOf("file_save_copies")[0]).toMatchObject({
      options: { sidecar: true, album: { typed: true, place: true, people: false, keywords: true, description: true } },
    });
  });

  it("an exact copy carries album info only in a file beside it", async () => {
    setup({ folder: "D:/Out" });
    await show(2);
    const dialog = await openDialog(1);
    const box = (name: RegExp) => within(dialog).getByRole("checkbox", { name });
    expect(within(dialog).getByRole("group", { name: "Info from the album" })).toHaveAccessibleDescription(
      "An exact copy cannot hold it. A file beside each copy can.",
    );
    expect(box(/^People/)).toBeDisabled();
    expect(within(dialog).getByTestId("copies-summary")).toHaveTextContent(/^1 exact copy$/);
    fireEvent.click(box(/Also write a \.xmp file/));
    expect(box(/^People/)).toBeEnabled();
    expect(within(dialog).getByTestId("copies-summary")).toHaveTextContent("1 exact copy, .xmp files beside them");
  });

  it("a choice remembered before album info opens with everything on", async () => {
    setup({ folder: "D:/Out", mode: "changed", album: undefined, sidecar: undefined } as never);
    await show(2);
    const dialog = await openDialog(1);
    expect(within(dialog).getByRole("checkbox", { name: /^People/ })).toBeChecked();
  });

  it("original files are always in their own format", async () => {
    // A value remembered before issue 279 could hold both.
    setup({ folder: "D:/Out", mode: "original", format: "jpeg" });
    await show(2);
    const dialog = await openDialog(1);
    const format = within(dialog).getByRole("combobox", { name: "Format" });
    expect(format).toHaveValue("keep");
    fireEvent.change(format, { target: { value: "webp" } });
    expect(within(dialog).getByRole("radio", { name: /Changed copies/ })).toBeChecked();
    fireEvent.click(within(dialog).getByRole("radio", { name: /Original files/ }));
    expect(format).toHaveValue("keep");
    expect(within(dialog).getByRole("button", { name: "Save" })).toHaveAccessibleDescription("1 exact copy");
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(callsOf("file_save_copies")).toHaveLength(1));
    expect(callsOf("file_save_copies")[0]).toMatchObject({ options: { mode: "original", format: "keep" } });
  });

  it("offers every format", async () => {
    setup({ folder: "D:/Out", mode: "changed", format: "webp" });
    await show(2);
    const dialog = await openDialog(1);
    const select = within(dialog).getByRole("combobox", { name: "Format" });
    expect(select).toHaveValue("webp");
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual([
      "Same as the photo",
      "JPEG",
      "PNG",
      "WebP",
      "TIFF (16-bit)",
    ]);
    expect(within(dialog).queryByRole("spinbutton", { name: /^Quality/ })).toBeNull();
  });

  it("Cancel saves nothing", async () => {
    setup({ folder: "D:/Out" });
    await show(2);
    const dialog = await openDialog(1);
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(callsOf("file_save_copies")).toEqual([]);
  });

  it("fills the dialog from the Website gallery preset and remembers its folder", async () => {
    setup({ folder: "D:/Out" });
    await show(2);
    const dialog = await openDialog(1);
    const preset = within(dialog).getByRole("combobox", { name: "Preset" });
    expect(preset).toHaveValue("");
    await waitFor(() => expect(within(preset).getAllByRole("option").map((o) => o.textContent)).toContain("Website gallery (built in)"));
    fireEvent.change(preset, { target: { value: "Website gallery" } });

    expect(within(dialog).getByRole("combobox", { name: "Format" })).toHaveValue("webp");
    expect(within(dialog).getByRole("checkbox", { name: "Lossless" })).not.toBeChecked();
    expect(within(dialog).getByRole("spinbutton", { name: /^Quality/ })).toHaveValue(85);
    expect(within(dialog).getByRole("spinbutton", { name: /Longest side/ })).toHaveValue(2560);
    expect(within(dialog).getByRole("checkbox", { name: "Convert to sRGB" })).toBeChecked();
    expect(within(dialog).getByRole("checkbox", { name: "Remove private camera details" })).toBeChecked();
    expect(within(dialog).getByRole("combobox", { name: "File names" })).toHaveValue("title");
    expect(within(dialog).getByRole("checkbox", { name: /^People/ })).not.toBeChecked();
    expect(within(dialog).getByRole("checkbox", { name: /^Star/ })).not.toBeChecked();
    expect(within(dialog).getByTestId("copies-summary")).toHaveTextContent(
      "1 photo → WebP, lossy, quality 85, longest side 2,560 px, under 3 MB, private camera details removed, sRGB, named from the title, with album info",
    );

    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(callsOf("file_save_copies")).toHaveLength(1));
    const sent = callsOf("file_save_copies")[0] as { options: typeof COPY_DEFAULTS };
    expect(sent.options).toMatchObject({ preset: "Website gallery", folder: "D:/Out", lossless: false, names: "title" });
    expect(callsOf("app_settings_set")).toEqual([
      { patch: { save_copies: sent.options, "save_copies.folders": { "Website gallery": "D:/Out" } } },
    ]);
  });

  it("says a preset was changed, and saves the choices as a preset of your own", async () => {
    setup({ folder: "D:/Out" });
    await show(2);
    const dialog = await openDialog(1);
    const preset = within(dialog).getByRole("combobox", { name: "Preset" });
    await waitFor(() => expect(within(preset).getAllByRole("option").length).toBeGreaterThan(1));
    fireEvent.change(preset, { target: { value: "Website gallery" } });
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /^People/ }));
    expect(preset).toHaveValue("");
    expect(within(dialog).getByText("Changed from Website gallery")).toBeInTheDocument();

    fireEvent.click(within(dialog).getByRole("button", { name: "Save as preset…" }));
    const form = within(dialog).getByRole("form", { name: "Save preset" });
    fireEvent.change(within(form).getByRole("textbox", { name: "Preset name" }), { target: { value: "website gallery" } });
    fireEvent.click(within(form).getByRole("button", { name: "Save preset" }));
    expect(within(form).getByText("A preset already has that name.")).toBeInTheDocument();
    fireEvent.change(within(form).getByRole("textbox", { name: "Preset name" }), { target: { value: " My  site " } });
    fireEvent.click(within(form).getByRole("button", { name: "Save preset" }));

    await waitFor(() => expect(callsOf("app_settings_set")).toHaveLength(1));
    const patch = (callsOf("app_settings_set")[0] as { patch: Record<string, unknown> }).patch;
    const saved = patch["save_copies.presets"] as { name: string; options: typeof COPY_DEFAULTS }[];
    expect(saved).toHaveLength(1);
    expect(saved[0]).toMatchObject({ name: "My site", options: { folder: null, preset: null, format: "webp" } });
    expect(saved[0]?.options.album.people).toBe(true);
    await waitFor(() => expect(preset).toHaveValue("My site"));
  });

  it("reads a preset from a file under a free name", async () => {
    const mine = { name: "Website gallery", options: { ...COPY_DEFAULTS, mode: "changed" as const, quality: 77 } };
    setup({ folder: "D:/Out" }, { file_copy_preset_read: () => mine });
    await show(2);
    const dialog = await openDialog(1);
    await waitFor(() =>
      expect(within(within(dialog).getByRole("combobox", { name: "Preset" })).getAllByRole("option").length).toBeGreaterThan(1),
    );
    fireEvent.click(within(dialog).getByRole("button", { name: "More for presets" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Read from a file…" }));
    await waitFor(() => expect(callsOf("app_settings_set")).toHaveLength(1));
    const patch = (callsOf("app_settings_set")[0] as { patch: Record<string, unknown> }).patch;
    expect(patch["save_copies.presets"]).toMatchObject([{ name: "Website gallery (2)", options: { quality: 77 } }]);
    expect(toasts().map((t) => t.message)).toContain("Added the preset Website gallery (2)");
  });

  it("renames and deletes a preset of your own, with its folder", async () => {
    const mine = { name: "Mine", options: { ...COPY_DEFAULTS, mode: "changed" as const, quality: 77 } };
    setup({ folder: "D:/Out", mode: "changed", quality: 77, preset: "Mine" });
    const before = useSettingsStore.getState().settings;
    if (before === null) throw new Error("no settings");
    useSettingsStore.setState({
      settings: { ...before, "save_copies.presets": [mine], "save_copies.folders": { Mine: "D:/Out", Other: "D:/X" } },
    });
    await show(2);
    const dialog = await openDialog(1);
    const preset = within(dialog).getByRole("combobox", { name: "Preset" });
    await waitFor(() => expect(within(preset).getAllByRole("option").length).toBeGreaterThan(1));
    expect(preset).toHaveValue("Mine");

    fireEvent.click(within(dialog).getByRole("button", { name: "More for presets" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Rename…" }));
    const form = within(dialog).getByRole("form", { name: "Rename" });
    fireEvent.change(within(form).getByRole("textbox", { name: "Preset name" }), { target: { value: "Site" } });
    fireEvent.click(within(form).getByRole("button", { name: "Rename" }));
    await waitFor(() => expect(callsOf("app_settings_set")).toHaveLength(1));
    const renamed = (callsOf("app_settings_set")[0] as { patch: Record<string, unknown> }).patch;
    expect(renamed["save_copies.presets"]).toMatchObject([{ name: "Site" }]);
    expect(renamed["save_copies.folders"]).toEqual({ Site: "D:/Out", Other: "D:/X" });
    await waitFor(() => expect(within(preset).getAllByRole("option").map((o) => o.textContent)).toContain("Site"));
    await waitFor(() => expect(preset).toHaveValue("Site"));
    expect(within(dialog).queryByText(/^Changed from/)).toBeNull();

    fireEvent.click(within(dialog).getByRole("button", { name: "More for presets" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Delete" }));
    await waitFor(() => expect(callsOf("app_settings_set")).toHaveLength(2));
    const deleted = (callsOf("app_settings_set")[1] as { patch: Record<string, unknown> }).patch;
    expect(deleted["save_copies.presets"]).toEqual([]);
    expect(deleted["save_copies.folders"]).toEqual({ Other: "D:/X" });
    await waitFor(() => expect(preset).toHaveValue(""));
    expect(within(dialog).getByRole("spinbutton", { name: /^Quality/ })).toHaveValue(77);
  });

  it("does not say a preset was saved when it could not be stored", async () => {
    setup(
      { folder: "D:/Out" },
      {
        app_settings_set: () => {
          throw new Error("disk full");
        },
      },
    );
    await show(2);
    const dialog = await openDialog(1);
    fireEvent.click(within(dialog).getByRole("button", { name: "Save as preset…" }));
    const form = within(dialog).getByRole("form", { name: "Save preset" });
    fireEvent.change(within(form).getByRole("textbox", { name: "Preset name" }), { target: { value: "Mine" } });
    fireEvent.click(within(form).getByRole("button", { name: "Save preset" }));
    await waitFor(() => expect(toasts().some((t) => t.kind === "error")).toBe(true));
    expect(toasts().map((t) => t.message)).not.toContain("Saved the preset Mine");
    expect(within(dialog).getByRole("form", { name: "Save preset" })).toBeInTheDocument();
  });

  it("a changed number is a changed preset", async () => {
    setup({ folder: "D:/Out" });
    await show(2);
    const dialog = await openDialog(1);
    const preset = within(dialog).getByRole("combobox", { name: "Preset" });
    await waitFor(() => expect(within(preset).getAllByRole("option").length).toBeGreaterThan(1));
    fireEvent.change(preset, { target: { value: "Website gallery" } });
    fireEvent.change(within(dialog).getByRole("spinbutton", { name: /^Quality/ }), { target: { value: "70" } });
    expect(preset).toHaveValue("");
    expect(within(dialog).getByText("Changed from Website gallery")).toBeInTheDocument();
  });

  it("a remembered preset that is gone leaves the choices with no preset", async () => {
    setup({ folder: "D:/Out", mode: "changed", quality: 77, preset: "Deleted since" });
    await show(2);
    const dialog = await openDialog(1);
    const preset = within(dialog).getByRole("combobox", { name: "Preset" });
    await waitFor(() => expect(preset).toHaveValue(""));
    expect(within(dialog).getByRole("spinbutton", { name: /^Quality/ })).toHaveValue(77);
    expect(within(dialog).queryByText(/^Changed from/)).toBeNull();
  });

});

describe("the job", () => {
  it("shows its progress under the top bar, and Cancel stops it", async () => {
    let finish: (out: SavedCopies) => void = () => {};
    setup(
      { folder: "D:/Out" },
      { file_save_copies: () => new Promise<SavedCopies>((resolve) => (finish = resolve)) },
    );
    await show(1, [2]);
    const dialog = await openDialog(0);
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    const bar = await screen.findByRole("region", { name: "Saving copies" });
    act(() => fake.emit("file_copies_progress", { done: 1, total: 2, current: "p2.jpg" }));
    expect(bar).toHaveTextContent("Saving copies: 1 of 2");
    fireEvent.click(within(bar).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(callsOf("file_copies_cancel")).toEqual([{}]));
    await act(async () => finish({ saved: 1, skipped: 0, failed: [], cancelled: true }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Saving copies" })).toBeNull());
    expect(toasts().map((t) => t.message)).toContain("Saved 1 copy. Cancelled");
    expect(useCopiesStore.getState().running).toBeNull();
  });

  it("ends with a toast that counts, names failures and offers Show in folder", async () => {
    setup();
    copiesToast({
      saved: 10,
      skipped: 2,
      failed: ["a", "b", "c", "d"].map((name) => ({ id: 1, name, message: "no" })),
      cancelled: false,
    });
    const [toast] = toasts();
    expect(toast?.kind).toBe("error");
    expect(toast?.message).toBe("Saved 10 copies. Skipped 2 videos or animated pictures. 4 failed: a, b, c…");
    act(() => toast?.action?.onAction());
    await waitFor(() => expect(callsOf("file_copies_reveal")).toEqual([{}]));
  });

  it("a single failure shows Rust's message and no Show in folder", () => {
    setup();
    copiesToast({ saved: 0, skipped: 0, failed: [{ id: 1, name: "a.jpg", message: "Couldn't save the copy: disk full" }], cancelled: false });
    expect(toasts().map((t) => [t.message, t.action])).toEqual([["Couldn't save the copy: disk full", undefined]]);
  });
});
