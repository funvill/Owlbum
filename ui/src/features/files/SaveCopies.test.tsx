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
    expect(callsOf("edit_save_as")).toEqual([]);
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
    expect(within(dialog).queryByRole("checkbox", { name: /Make them smaller/ })).toBeNull();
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

  it("refuses a quality out of range", async () => {
    setup({ folder: "D:/Out", mode: "changed" });
    await show(2);
    const dialog = await openDialog(1);
    fireEvent.change(within(dialog).getByRole("spinbutton", { name: /JPEG quality/ }), { target: { value: "20" } });
    expect(within(dialog).getAllByText("A whole number from 50 to 100").length).toBeGreaterThan(0);
    expect(within(dialog).getByRole("button", { name: "Save" })).toHaveAttribute("aria-disabled", "true");
  });

  it("Cancel saves nothing", async () => {
    setup({ folder: "D:/Out" });
    await show(2);
    const dialog = await openDialog(1);
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(callsOf("file_save_copies")).toEqual([]);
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
