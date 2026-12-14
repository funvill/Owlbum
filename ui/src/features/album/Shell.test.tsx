import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../api";
import type { AppError, Recent } from "../../api";
import type { AlbumStatus } from "../../api/bindings/AlbumStatus";
import type { ScanProgress } from "../../api/bindings/ScanProgress";
import { appError, createFakeApi, defaultHandlers } from "../../api/fake";
import type { FakeApi, FakeHandlers } from "../../api/fake";
import { fakeStatus } from "../../api/fake/album";
import { defaultSettings } from "../../api/fake/app";
import { Toasts, useToasts } from "../../controls";
import { albumText } from "../../text/album";
import { aboutText, moreText, settingsText } from "../../text/app";
import { useSettingsStore } from "../app/settings";
import { shortcutsText } from "../../text/keys";
import { seriousFindings } from "../../test/axe";
import { read, srcDir } from "../../test/sources";
import { join } from "node:path";
import { createQueryFake } from "../../api/fake/query";
import { gridText } from "../../text/grid";
import { resetGrid, useGridStore } from "../grid";
import { resetFullScreen, useFullScreenStore } from "../viewer/fullScreen";
import { resetSlideshow, useSlideshowStore } from "../viewer/slideshowState";
import { Shell } from "./Shell";
import { LATE_SCAN_SHOW_MS, resetAlbumSession, useAlbumStore } from "./session";

const initial = useAlbumStore.getState();

beforeEach(() => {
  resetGrid();
  resetFullScreen();
  resetSlideshow();
  resetAlbumSession();
  useAlbumStore.setState(initial, true);
  useToasts.setState({ toasts: [] });
});

/** A promise and its resolve/reject, for an answer a test hands out later. */
function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function recent(root: string, exists = true): Recent {
  return { root, name: root.split("\\").pop() ?? root, opened_at: 0, exists };
}

/** Renders the window with the fake backend and waits for start-up. */
async function shell(overrides: Partial<FakeHandlers> = {}): Promise<FakeApi> {
  const fake = createFakeApi(overrides);
  setApi(fake);
  render(
    <>
      <Shell />
      <Toasts />
    </>,
  );
  await waitFor(() => expect(fake.calls.some((c) => c.command === "app_startup")).toBe(true));
  await act(async () => {});
  return fake;
}

/** The body's message, when it shows one. */
async function bodySays(text: string) {
  await waitFor(() => expect(document.querySelector(".ow-body__message")).toHaveTextContent(text));
}

function opens(fake: FakeApi) {
  return fake.calls.filter((c) => c.command === "album_open").map((c) => c.args);
}

const progress = (p: Partial<ScanProgress>): ScanProgress => ({
  phase: "reading",
  found: 0,
  done: 0,
  failed: 0,
  step: 0,
  step_total: 0,
  finished: false,
  cancelled: false,
  ...p,
});

/** A fake whose album_open answers `status` for any path, and album_status the same. */
function withStatus(status: AlbumStatus, extra: Partial<FakeHandlers> = {}): Partial<FakeHandlers> {
  return {
    album_open: () => ({ status, session: null }),
    album_status: () => status,
    ...extra,
  };
}

describe("start screen", () => {
  it("shows the heading, Open folder and the recent list, with folders not found greyed out", async () => {
    const fake = await shell({
      app_startup: (a) => ({
        ...(defaultHandlers.app_startup(a) as Awaited<ReturnType<FakeHandlers["app_startup"]>>),
        recent: [recent("D:\\Photos\\Trip"), recent("E:\\Old\\Album", false)],
        settings: { ...defaultSettings, reopen_last: false },
      }),
    });
    expect(screen.getByRole("heading", { level: 1, name: albumText.startHeading })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: albumText.openFolder })).toBeInTheDocument();
    const list = screen.getByRole("list");
    expect(within(list).getAllByRole("listitem")).toHaveLength(2);
    const gone = within(list).getByRole("button", { name: /E:\\Old\\Album/ });
    expect(gone).toHaveAttribute("aria-disabled", "true");
    expect(gone).toHaveTextContent(albumText.notFound);

    await userEvent.click(gone);
    expect(opens(fake)).toEqual([]);

    await userEvent.click(within(list).getByRole("button", { name: /D:\\Photos\\Trip/ }));
    expect(opens(fake)).toEqual([
      { path: "D:\\Photos\\Trip", options: { take_lock: false, view_only: false, restore_backup: false } },
    ]);
    expect(await seriousFindings(document.body)).toEqual([]);
  });

  it("removes a recent entry with its x and touches nothing else", async () => {
    const fake = await shell({
      app_startup: (a) => ({
        ...(defaultHandlers.app_startup(a) as Awaited<ReturnType<FakeHandlers["app_startup"]>>),
        recent: [recent("D:\\Photos\\Trip", false)],
      }),
      app_recent_remove: () => [],
    });
    await userEvent.click(screen.getByRole("button", { name: albumText.removeRecent }));
    expect(fake.calls.filter((c) => c.command === "app_recent_remove")).toEqual([
      { command: "app_recent_remove", args: { root: "D:\\Photos\\Trip" } },
    ]);
    expect(screen.queryByRole("list")).toBeNull();
    expect(opens(fake)).toEqual([]);
  });
});

describe("opening a folder", () => {
  it("opens the folder the dialog picked, once, and a cancelled dialog does nothing", async () => {
    let picked: string | null = null;
    const fake = await shell({ app_pick_folder: () => picked });
    await userEvent.click(screen.getByRole("button", { name: albumText.openFolder }));
    expect(opens(fake)).toEqual([]);
    picked = "D:\\Photos";
    await userEvent.click(screen.getByRole("button", { name: albumText.openFolder }));
    expect(opens(fake)).toHaveLength(1);
    await bodySays(albumText.scanFirst);
  });

  it("shows Opening… until album_open answers, then never the filter's empty text", async () => {
    const answer = deferred<{ status: AlbumStatus; session: null }>();
    const fake = await shell({ album_open: () => answer.promise });
    act(() => fake.emit("open_folder", { path: "D:\\Photos\\Trip", photo: null }));
    expect(await screen.findByText(albumText.opening("Trip"))).toBeInTheDocument();
    expect(screen.queryByText(/No photos match/)).toBeNull();
    await act(async () => answer.resolve({ status: fakeStatus("D:\\Photos\\Trip"), session: null }));
    await bodySays(albumText.scanFirst);
  });

  it("goes from Scanning the folder to No photos in this folder when the scan ends empty", async () => {
    let status = fakeStatus("D:\\Empty");
    const fake = await shell({ album_open: () => ({ status, session: null }), album_status: () => status });
    act(() => fake.emit("open_folder", { path: "D:\\Empty", photo: null }));
    await bodySays(albumText.scanFirst);
    status = { ...status, scanning: false };
    act(() => fake.emit("scan_progress", progress({ phase: "idle", finished: true })));
    expect(await screen.findByText(albumText.noPhotos)).toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("shows the review screen as soon as the album holds photos, before the scan ends", async () => {
    let status = fakeStatus("D:\\Trip");
    const fake = await shell({
      album_open: () => ({ status, session: null }),
      album_status: () => status,
    });
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    await bodySays(albumText.scanFirst);
    expect(screen.queryByRole("search", { name: "Filter photos" })).toBeNull();
    status = { ...status, photos: 3 };
    act(() => fake.emit("album_changed", { revision: 1, reason: "scan" }));
    expect(await screen.findByRole("region", { name: albumText.photosRegion }, { timeout: 3000 })).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toBeInTheDocument();
    // The filter bar shows once the album holds photos.
    expect(screen.getByRole("search", { name: "Filter photos" })).toBeInTheDocument();
  });

  it("does nothing when the folder already open is opened again", async () => {
    const fake = await shell();
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    await bodySays(albumText.scanFirst);
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    await act(async () => {});
    expect(opens(fake)).toHaveLength(1);
  });

  it("ignores the answer of an older open", async () => {
    const first = deferred<{ status: AlbumStatus; session: null }>();
    const fake = await shell({
      album_open: ({ path }) =>
        path === "D:\\Old" ? first.promise : { status: fakeStatus(path, { photos: 2 }), session: null },
    });
    act(() => fake.emit("open_folder", { path: "D:\\Old", photo: null }));
    act(() => fake.emit("open_folder", { path: "D:\\New", photo: null }));
    await screen.findByRole("region", { name: albumText.photosRegion });
    await act(async () => first.resolve({ status: fakeStatus("D:\\Old"), session: null }));
    expect(useAlbumStore.getState().status?.folder).toBe("D:\\New");
  });

  it("reads the status again when the scan ended before album_open answered", async () => {
    const answer = deferred<{ status: AlbumStatus; session: null }>();
    const done = fakeStatus("D:\\Small", { scanning: false, photos: 0 });
    const fake = await shell({ album_open: () => answer.promise, album_status: () => done });
    act(() => fake.emit("open_folder", { path: "D:\\Small", photo: null }));
    await screen.findByText(albumText.opening("Small"));
    act(() => fake.emit("scan_progress", progress({ phase: "idle", finished: true })));
    await act(async () => answer.resolve({ status: fakeStatus("D:\\Small"), session: null }));
    expect(await screen.findByText(albumText.noPhotos)).toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("shows a toast and stays on the start screen when the folder cannot be opened", async () => {
    await shell({
      album_open: () => {
        throw appError("not_a_folder", "Not a readable folder: D:\\Gone");
      },
    });
    act(() => void useAlbumStore.getState().openFolder("D:\\Gone"));
    expect(await screen.findByText(albumText.couldNotOpen("Gone", "Not a readable folder: D:\\Gone"))).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: albumText.startHeading })).toBeInTheDocument();
  });

  it("shows the drop outline while a drag is over the window, and a toast for a drop of nothing", async () => {
    const fake = await shell();
    act(() => fake.emit("folder_drop", { phase: "over" }));
    expect(screen.getByText(albumText.dropHere)).toBeInTheDocument();
    act(() => fake.emit("folder_drop", { phase: "left" }));
    expect(screen.queryByText(albumText.dropHere)).toBeNull();
    act(() => fake.emit("folder_drop", { phase: "refused" }));
    expect(await screen.findByText(albumText.dropAFolder)).toBeInTheDocument();
  });

  it("closes the folder and shows the start screen", async () => {
    const fake = await shell();
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    await screen.findByRole("button", { name: albumText.open });
    // Close folder is in the More menu only, not the top bar (issue 263).
    expect(screen.queryByRole("button", { name: moreText.closeFolder })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: moreText.open }));
    await userEvent.click(screen.getByRole("menuitem", { name: moreText.closeFolder }));
    await waitFor(() => expect(fake.calls.some((c) => c.command === "album_close")).toBe(true));
    expect(screen.getByRole("heading", { level: 1, name: albumText.startHeading })).toBeInTheDocument();
  });
});

describe("the grid in the window", () => {
  it("fills the review screen, has its size slider in the top bar, and lets its result go on close", async () => {
    const album = createQueryFake([
      { id: 1, rel_path: "a.jpg", date: "2024-01-01T00:00:01" },
      { id: 2, rel_path: "b.jpg", date: "2024-01-01T00:00:02" },
    ]);
    const fake = await shell({
      ...album.handlers,
      album_open: () => ({ status: { ...fakeStatus("D:\\Trip"), photos: 2 }, session: null }),
    });
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    const region = await screen.findByRole("region", { name: albumText.photosRegion });
    const grid = await within(region).findByRole("grid", { name: gridText.label });
    await waitFor(() => expect(within(grid).getAllByRole("gridcell")).toHaveLength(2));
    expect(within(document.querySelector<HTMLElement>(".ow-topbar")!).getByRole("slider", { name: gridText.thumbSize })).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: moreText.open }));
    await userEvent.click(screen.getByRole("menuitem", { name: moreText.closeFolder }));
    await waitFor(() => expect(useGridStore.getState().result).toBeNull());
  });
});

describe("the review screen's keys and bars in the window", () => {
  async function review() {
    const album = createQueryFake([
      { id: 1, rel_path: "a.jpg", date: "2024-01-01T00:00:01" },
      { id: 2, rel_path: "b.jpg", date: "2024-01-01T00:00:02" },
    ]);
    const fake = await shell({
      ...album.handlers,
      album_open: () => ({ status: { ...fakeStatus("D:\\Trip"), photos: 2 }, session: null }),
    });
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    await waitFor(() => expect(useGridStore.getState().result?.count).toBe(2));
    return fake;
  }

  it("cycles F11 through full screen, the slideshow and back; Esc leaves at once (issue 225)", async () => {
    const fake = await review();
    const fullScreen = () =>
      fake.calls.filter((c) => c.command === "app_full_screen").map((c) => (c.args as { on: boolean }).on);
    const slideshow = () => document.querySelector(".ow-slideshow");
    await userEvent.keyboard("{F11}");
    expect(fullScreen()).toEqual([true]);
    expect(slideshow()).toBeNull();
    await userEvent.keyboard("{F11}");
    await waitFor(() => expect(slideshow()).not.toBeNull());
    expect(useFullScreenStore.getState().step).toBe("slideshow");
    await userEvent.keyboard("{F11}");
    await waitFor(() => expect(slideshow()).toBeNull());
    expect(fullScreen()).toEqual([true, false]);
    expect(useFullScreenStore.getState().step).toBe("window");
    // Esc in full screen leaves it, and does not reach the review screen.
    await userEvent.keyboard("{F11}");
    await userEvent.keyboard("{Escape}");
    expect(fullScreen()).toEqual([true, false, true, false]);
    // Esc in the slideshow ends it and leaves full screen at once.
    await userEvent.keyboard("{F11}{F11}");
    await waitFor(() => expect(slideshow()).not.toBeNull());
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(slideshow()).toBeNull());
    expect(fullScreen()).toEqual([true, false, true, false, true, false]);
    expect(useSlideshowStore.getState().open).toBe(false);
  });

  it("goes straight back to the window on the second F11 with nothing to show (issue 225)", async () => {
    const fake = await shell();
    await userEvent.keyboard("{F11}{F11}");
    expect(fake.calls.filter((c) => c.command === "app_full_screen").map((c) => c.args)).toEqual([{ on: true }, { on: false }]);
    expect(useSlideshowStore.getState().open).toBe(false);
  });

  it("toggles the thumbnails once for one press of T (issue 207)", async () => {
    const fake = await review();
    await userEvent.keyboard("t");
    await waitFor(() => expect(useSettingsStore.getState().settings?.["panel.grid_shown"]).toBe(false));
    await act(async () => {});
    const sets = fake.calls.filter(
      (c) => c.command === "app_settings_set" && "panel.grid_shown" in (c.args as { patch: object }).patch,
    );
    expect(sets).toHaveLength(1);
  });

  it("has the search box at the top bar's left with no wordmark, and the count and Filters under it (issues 196, 228)", async () => {
    await review();
    const top = document.querySelector<HTMLElement>(".ow-topbar")!;
    expect(within(top).queryByText("Owlbum")).toBeNull();
    const left = top.querySelector<HTMLElement>(".ow-topbar__left")!;
    expect(within(left).getByRole("searchbox", { name: "Search photos" })).toBeInTheDocument();
    expect(within(top).queryByRole("button", { name: "Filters" })).toBeNull();
    const bar = screen.getByRole("search", { name: "Filter photos" });
    expect(within(bar).getByText("2 photos")).toBeInTheDocument();
    expect(within(bar).getByRole("button", { name: "Filters" })).toBeInTheDocument();
    expect(within(bar).queryByRole("checkbox", { name: "Stack similar" })).toBeNull();
  });

  it("aligns every top bar group to the top, one control high, in line with the search box (issue 228)", () => {
    const css = read(join(srcDir, "features", "album", "Shell.css"));
    const rule = (selector: string) => {
      const start = css.indexOf(`${selector} {`);
      return css.slice(start, css.indexOf("}", start));
    };
    expect(rule(".ow-topbar")).toContain("align-items: flex-start");
    expect(rule(".ow-topbar__left")).toContain("align-items: flex-start");
    expect(rule(".ow-topbar__right")).toContain("height: var(--size-control)");
    expect(rule(".ow-topbar__settings")).toContain("height: var(--size-control)");
    expect(rule(".ow-topbar .ow-query-box")).toContain("padding-top: 0");
  });
});

describe("opening a picture (Owlbum opening pictures from the file manager)", () => {
  const trip = () =>
    createQueryFake([
      { id: 1, rel_path: "a.jpg", date: "2024-01-01T00:00:01" },
      { id: 2, rel_path: "b.jpg", date: "2024-01-01T00:00:02" },
      { id: 3, rel_path: "c.jpg", date: "2024-01-01T00:00:03" },
    ]);
  const byPath: Record<string, number> = { "D:\\Trip\\b.jpg": 2, "D:\\Trip\\c.jpg": 3 };

  it("opens the folder a launch named with the picture current, whatever the saved session said", async () => {
    const album = trip();
    await shell({
      ...album.handlers,
      app_startup: () => ({
        ...defaultHandlers.app_startup({}),
        launch_folder: "D:\\Trip",
        launch_photo: "D:\\Trip\\b.jpg",
      }),
      album_open: () => ({
        status: { ...fakeStatus("D:\\Trip"), photos: 3, scanning: false },
        session: { view: "map", selected_id: 3, search: "beach" },
      }),
      photo_find: ({ path }) => byPath[path] ?? null,
    });
    await waitFor(() => expect(useGridStore.getState().current).toEqual({ id: 2, index: 1 }));
    expect(useGridStore.getState().query.view).toBe("grid");
    expect(useGridStore.getState().query.search).toBeNull();
  });

  it("shows the picture a second launch hands to the folder already open", async () => {
    const album = trip();
    const fake = await shell({
      ...album.handlers,
      album_open: () => ({ status: { ...fakeStatus("D:\\Trip"), photos: 3, scanning: false }, session: null }),
      photo_find: ({ path }) => byPath[path] ?? null,
    });
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    await waitFor(() => expect(useGridStore.getState().current?.id).toBe(1));
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: "D:\\Trip\\c.jpg" }));
    await waitFor(() => expect(useGridStore.getState().current).toEqual({ id: 3, index: 2 }));
    expect(opens(fake)).toHaveLength(1);
    expect(useGridStore.getState().selection).toEqual([3]);
  });

  it("shows a picture the scan had not reached yet once it is found", async () => {
    const album = trip();
    let found = false;
    let status = { ...fakeStatus("D:\\Trip"), photos: 3 };
    const fake = await shell({
      ...album.handlers,
      album_open: () => ({ status, session: null }),
      album_status: () => status,
      photo_find: () => (found ? 3 : null),
    });
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: "D:\\Trip\\c.jpg" }));
    await waitFor(() => expect(useGridStore.getState().current?.id).toBe(1));
    found = true;
    status = { ...status, scanning: false };
    act(() => fake.emit("scan_progress", progress({ phase: "idle", finished: true })));
    await waitFor(() => expect(useGridStore.getState().current).toEqual({ id: 3, index: 2 }));
  });
});

describe("the accessibility baseline", () => {
  async function review() {
    const album = createQueryFake([
      { id: 1, rel_path: "a.jpg", date: "2024-01-01T00:00:01" },
      { id: 2, rel_path: "b.jpg", date: "2024-01-01T00:00:02" },
    ]);
    const fake = await shell({
      ...album.handlers,
      album_open: () => ({ status: { ...fakeStatus("D:\\Trip"), photos: 2 }, session: null }),
    });
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    const grid = await screen.findByRole("grid", { name: gridText.label });
    await waitFor(() => expect(within(grid).getAllByRole("gridcell")).toHaveLength(2));
    return grid;
  }

  const region = (name: string) => document.querySelector<HTMLElement>(`[data-region="${name}"]`)!;

  it("has the window regions as landmarks", async () => {
    await review();
    // A details panel heading is a <header> too, but inside the aside it is no banner (axe knows; jsdom does not).
    expect(screen.getAllByRole("banner")).toContain(region("top"));
    expect(screen.getByRole("search", { name: "Filter photos" })).toBe(region("filters"));
    expect(region("top")).toContainElement(screen.getByRole("search", { name: "Photo search" }));
    expect(screen.getByRole("main")).toContainElement(region("grid"));
    expect(screen.getByRole("main")).toContainElement(region("preview"));
    expect(screen.getByRole("complementary", { name: "Details" })).toBeInTheDocument();
  });

  it("moves focus through the regions with F6 and back with Shift+F6", async () => {
    const grid = await review();
    const order = ["top", "filters", "grid", "preview", "details"];
    const where = () => order.find((name) => region(name).contains(document.activeElement));

    for (const name of order) {
      await userEvent.keyboard("{F6}");
      expect(where()).toBe(name);
    }
    // It wraps around, and lands on the grid's current cell, not its view bar.
    await userEvent.keyboard("{F6}{F6}{F6}");
    expect(where()).toBe("grid");
    expect(grid).toContainElement(document.activeElement as HTMLElement);
    await userEvent.keyboard("{Shift>}{F6}{/Shift}");
    expect(where()).toBe("filters");
    await userEvent.keyboard("{Shift>}{F6}{F6}{/Shift}");
    expect(where()).toBe("details");
  });

  it("leaves the search box with F6", async () => {
    await review();
    const search = within(region("top")).getByRole("searchbox");
    search.focus();
    await userEvent.keyboard("{F6}");
    expect(region("filters")).toContainElement(document.activeElement as HTMLElement);
    // Back to the top bar comes back to the search box.
    await userEvent.keyboard("{Shift>}{F6}{/Shift}");
    expect(search).toHaveFocus();
  });

  it("puts the search box at the left of the top bar, in line with the folder buttons, and the folder in no bar", async () => {
    await review();
    const top = region("top");
    const search = within(top).getByRole("searchbox", { name: "Search photos" });
    const open = within(top).getByRole("button", { name: albumText.open });
    expect(search.compareDocumentPosition(open) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(region("filters")).queryByRole("searchbox")).toBeNull();
    // The album's folder is in the window title (set by Rust), not the top bar.
    expect(top).not.toHaveTextContent("D:\\Trip");
  });

  it("puts everything in a landmark and passes the automated check", async () => {
    await review();
    expect(await seriousFindings(document.body, { landmarks: true })).toEqual([]);
  });
});

describe("questions when opening", () => {
  const stale: AppError = appError("album_lock_stale", "This album looks open on STUDIO-PC, last seen 2026-11-20 14:03.", {
    host: "STUDIO-PC",
    last_seen: 0,
  });

  function asking(error: AppError): Partial<FakeHandlers> {
    return {
      album_open: ({ options }) => {
        if (options === null || (!options.take_lock && !options.view_only && !options.restore_backup)) throw error;
        return { status: fakeStatus("D:\\Trip"), session: null };
      },
    };
  }

  it("asks about a stale lock with Open view-only focused, and Esc chooses it", async () => {
    const fake = await shell(asking(stale));
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(stale.message)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: albumText.openViewOnly })).toHaveFocus();
    expect(await seriousFindings(dialog)).toEqual([]);
    await userEvent.keyboard("{Escape}");
    expect(opens(fake).at(-1)).toEqual({
      path: "D:\\Trip",
      options: { take_lock: false, view_only: true, restore_backup: false },
    });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("opens anyway by taking the lock", async () => {
    const fake = await shell(asking(stale));
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    await userEvent.click(await screen.findByRole("button", { name: albumText.openAnyway }));
    expect(opens(fake).at(-1)).toMatchObject({ options: { take_lock: true } });
  });

  it("offers to restore a damaged database's backup, and Cancel does nothing more", async () => {
    const damaged = appError("album_damaged", "This album's database is damaged. Owlbum can restore the backup from 2026-11-24.", {
      backup_date: "2026-11-24",
    });
    const fake = await shell(asking(damaged));
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("button", { name: albumText.cancel })).toHaveFocus();
    await userEvent.click(within(dialog).getByRole("button", { name: albumText.restoreBackup }));
    expect(opens(fake).at(-1)).toMatchObject({ options: { restore_backup: true } });

    act(() => fake.emit("open_folder", { path: "D:\\Other", photo: null }));
    await userEvent.click(await screen.findByRole("button", { name: albumText.cancel }));
    expect(opens(fake)).toHaveLength(3);
    expect(screen.getByRole("heading", { level: 1, name: albumText.startHeading })).toBeInTheDocument();
  });

  it("has no Restore backup when there is none", async () => {
    const fake = await shell(asking(appError("album_damaged", "No backup.", { backup_date: null })));
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).queryByRole("button", { name: albumText.restoreBackup })).toBeNull();
    await userEvent.click(within(dialog).getByRole("button", { name: albumText.openViewOnly }));
    expect(opens(fake).at(-1)).toMatchObject({ options: { view_only: true } });
  });
});

describe("start-up", () => {
  it("opens the launch folder, else the folder to reopen", async () => {
    const fake = await shell({
      app_startup: (a) => ({
        ...(defaultHandlers.app_startup(a) as Awaited<ReturnType<FakeHandlers["app_startup"]>>),
        launch_folder: "D:\\Launch",
        reopen: null,
      }),
    });
    expect(opens(fake)).toEqual([{ path: "D:\\Launch", options: expect.anything() }]);
  });

  it("reopens the newest recent folder", async () => {
    const fake = await shell({
      app_startup: (a) => ({
        ...(defaultHandlers.app_startup(a) as Awaited<ReturnType<FakeHandlers["app_startup"]>>),
        reopen: "D:\\Last",
        recent: [recent("D:\\Last")],
      }),
    });
    expect(opens(fake).map((o) => (o as { path: string }).path)).toEqual(["D:\\Last"]);
  });

  it("says when the last folder is not available, and shows the start screen", async () => {
    await shell({
      app_startup: (a) => ({
        ...(defaultHandlers.app_startup(a) as Awaited<ReturnType<FakeHandlers["app_startup"]>>),
        recent: [recent("E:\\Old\\Album", false)],
      }),
    });
    expect(await screen.findByText(albumText.lastFolderMissing("Album"))).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: albumText.startHeading })).toBeInTheDocument();
  });
});

describe("top bar and banners", () => {
  async function openWith(status: AlbumStatus, extra: Partial<FakeHandlers> = {}) {
    const fake = await shell(withStatus(status, extra));
    act(() => fake.emit("open_folder", { path: status.folder, photo: null }));
    await screen.findByRole("button", { name: albumText.open });
    return fake;
  }

  const cases: [Partial<AlbumStatus>, string, string | null][] = [
    [{ view_only: "locked", lock_host: "STUDIO-PC" }, albumText.viewOnlyLocked("STUDIO-PC"), albumText.tryAgain],
    [{ view_only: "read_only" }, albumText.viewOnlyReadOnly, null],
    [{ view_only: "read_only", in_memory: true }, albumText.viewOnlyInMemory, null],
    [{ view_only: "newer" }, albumText.viewOnlyNewer, null],
    [{ view_only: "damaged" }, albumText.viewOnlyDamaged, albumText.restoreBackupEllipsis],
    [{ view_only: "chosen", lock_host: "STUDIO-PC" }, albumText.viewOnlyChosenHost("STUDIO-PC"), albumText.openForChanges],
    [{ view_only: "chosen" }, albumText.viewOnlyChosen, albumText.openForChanges],
  ];

  it.each(cases)("shows the banner for %o", async (fields, text, action) => {
    await openWith(fakeStatus("D:\\Trip", fields));
    expect(screen.getByText(text)).toBeInTheDocument();
    expect(screen.getByText(albumText.viewOnlyBadge)).toBeInTheDocument();
    if (action !== null) expect(screen.getByRole("button", { name: action })).toBeInTheDocument();
  });

  it("re-opens for changes: with the lock taken when another computer may have it", async () => {
    const fake = await openWith(fakeStatus("D:\\Trip", { view_only: "chosen", lock_host: "STUDIO-PC" }));
    await userEvent.click(screen.getByRole("button", { name: albumText.openForChanges }));
    expect(opens(fake).at(-1)).toMatchObject({ path: "D:\\Trip", options: { take_lock: true } });
  });

  it("shows no banner and no badge for an album that can be changed", async () => {
    await openWith(fakeStatus("D:\\Trip"));
    expect(screen.queryByText(albumText.viewOnlyBadge)).toBeNull();
    expect(screen.queryByRole("status", { name: /View only/ })).toBeNull();
  });

  it("names the conflict copy and hides it when dismissed", async () => {
    await openWith(fakeStatus("D:\\Trip", { conflict_file: "owlbum (conflict).sqlite" }));
    const text = albumText.conflict("owlbum (conflict).sqlite");
    expect(screen.getByText(text)).toBeInTheDocument();
    const banner = screen.getByText(text).closest(".ow-banner") as HTMLElement;
    await userEvent.click(within(banner).getByRole("button"));
    expect(screen.queryByText(text)).toBeNull();
  });

  it("offers Show whole album for a scoped open, which opens the root; the folder is in the window title", async () => {
    const fake = await openWith(
      fakeStatus("D:\\Photos\\2024\\Trip", { root: "D:\\Photos", scope: "2024/Trip", name: "Trip" }),
    );
    expect(screen.queryByText("D:\\Photos")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: albumText.showWholeAlbum }));
    expect(opens(fake).at(-1)).toMatchObject({ path: "D:\\Photos" });
  });

  it("reads the status again when album_changed says it changed", async () => {
    let status = fakeStatus("D:\\Trip", { scanning: false });
    const fake = await shell({ album_open: () => ({ status, session: null }), album_status: () => status });
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    await screen.findByRole("button", { name: albumText.open });
    status = { ...status, view_only: "locked", lock_host: "THERE" };
    act(() => fake.emit("album_changed", { revision: 1, reason: "status" }));
    expect(await screen.findByText(albumText.viewOnlyLocked("THERE"))).toBeInTheDocument();
  });

  it("says once per session that the folder can't be watched", async () => {
    const status = fakeStatus("D:\\Share", {
      scanning: false,
      scan: { ...fakeStatus("x").scan, watching: false },
    });
    const fake = await openWith(status);
    expect(await screen.findByText(albumText.notWatching)).toBeInTheDocument();
    useToasts.setState({ toasts: [] });
    act(() => fake.emit("album_changed", { revision: 1, reason: "status" }));
    act(() => fake.emit("open_folder", { path: "D:\\Other", photo: null }));
    await act(async () => {});
    expect(screen.queryByText(albumText.notWatching)).toBeNull();
  });
});

describe("reading bar", () => {
  it("shows a later scan only once it has run for a second", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const fake = await shell(withStatus(fakeStatus("D:\\Trip", { scanning: false, photos: 4 })));
      act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
      await screen.findByRole("region", { name: albumText.photosRegion });
      expect(screen.queryByRole("progressbar")).toBeNull();

      act(() => fake.emit("scan_progress", progress({ phase: "walking" })));
      act(() => vi.advanceTimersByTime(LATE_SCAN_SHOW_MS - 100));
      expect(screen.queryByRole("progressbar")).toBeNull();
      act(() => fake.emit("scan_progress", progress({ phase: "idle", finished: true })));
      act(() => vi.advanceTimersByTime(1000));
      expect(screen.queryByRole("progressbar")).toBeNull();

      act(() => fake.emit("scan_progress", progress({ phase: "reading", found: 10, done: 2 })));
      act(() => vi.advanceTimersByTime(LATE_SCAN_SHOW_MS));
      expect(screen.getByRole("progressbar")).toBeInTheDocument();
      expect(screen.getByText(albumText.scanReading(2, 10))).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("does not bring back the last album's scan after another folder opens (issue 299)", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      let folder = "D:\\Trip";
      const fake = await shell({
        album_open: ({ path }) => {
          folder = path;
          return { status: fakeStatus(path, { scanning: false, photos: 4 }), session: null };
        },
        album_status: () => fakeStatus(folder, { scanning: false, photos: 4 }),
      });
      act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
      await screen.findByRole("region", { name: albumText.photosRegion });
      // A watch rescan of the first folder starts; its bar waits a second…
      act(() => fake.emit("scan_progress", progress({ phase: "walking" })));
      // …and another folder, whose scan has ended, opens before then.
      await act(async () => useAlbumStore.getState().openFolder("D:\\Small"));
      await waitFor(() => expect(useAlbumStore.getState().status?.folder).toBe("D:\\Small"));
      act(() => vi.advanceTimersByTime(LATE_SCAN_SHOW_MS * 2));
      expect(useAlbumStore.getState().reading).toBeNull();
      expect(screen.queryByRole("progressbar")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows a later scan in the filter row, so nothing moves as it comes and goes (issue 360)", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const fake = await shell(withStatus(fakeStatus("D:\\Trip", { scanning: false, photos: 4 })));
      act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
      await screen.findByRole("region", { name: albumText.photosRegion });
      const rows = () => [...document.querySelector(".ow-shell")!.children].map((e) => e.className);
      const before = rows();
      for (let scan = 0; scan < 3; scan++) {
        act(() => fake.emit("scan_progress", progress({ phase: "reading", found: 10, done: 2 })));
        act(() => vi.advanceTimersByTime(LATE_SCAN_SHOW_MS));
        const row = document.querySelector<HTMLElement>('[data-region="filters"]')!;
        expect(within(row).getByRole("progressbar")).toBeInTheDocument();
        expect(rows()).toEqual(before);
        act(() => fake.emit("scan_progress", progress({ phase: "idle", finished: true })));
        expect(screen.queryByRole("progressbar")).toBeNull();
        expect(rows()).toEqual(before);
      }
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps a row of its own while there is no filter row: a new album's first scan (issue 360)", async () => {
    const fake = await shell();
    act(() => fake.emit("open_folder", { path: "D:\\New", photo: null }));
    const bar = await screen.findByRole("region", { name: albumText.readingRegion });
    expect(bar.parentElement).toHaveClass("ow-shell");
    expect(document.querySelector('[data-region="filters"]')).toBeNull();
  });

  it("says Rescanning the folder for a later scan (issue 228)", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const fake = await shell(withStatus(fakeStatus("D:\\Trip", { scanning: false, photos: 4 })));
      act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
      await screen.findByRole("region", { name: albumText.photosRegion });
      act(() => fake.emit("scan_progress", progress({ phase: "walking" })));
      act(() => vi.advanceTimersByTime(LATE_SCAN_SHOW_MS));
      expect(screen.getByRole("progressbar", { name: "Rescanning the folder…" })).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("says Scanning the folder for a new album's first scan (issue 228)", async () => {
    const fake = await shell();
    act(() => fake.emit("open_folder", { path: "D:\\New", photo: null }));
    expect(await screen.findByRole("progressbar", { name: "Scanning the folder…" })).toBeInTheDocument();
    expect(screen.queryByText("Rescanning the folder…")).toBeNull();
  });
});

describe("the More menu, the keys and the top bar's gear (docs/08-desktop-and-release.md)", () => {
  const more = () => screen.getByRole("button", { name: moreText.open });
  const choose = async (name: string, role: "menuitem" | "menuitemcheckbox" = "menuitem") => {
    await userEvent.click(more());
    await userEvent.click(within(screen.getByRole("menu", { name: moreText.open })).getByRole(role, { name }));
  };

  it("holds the old menu bar's commands and Tidy, with no Tidy button (issue 197)", async () => {
    const fake = await shell();
    expect(screen.queryByRole("button", { name: albumText.tidy })).toBeNull();
    await userEvent.click(more());
    const menu = screen.getByRole("menu", { name: moreText.open });
    // With no album, the album's own commands are off.
    expect(within(menu).getByRole("menuitem", { name: moreText.closeFolder })).toHaveAttribute("aria-disabled", "true");
    expect(within(menu).getByRole("menuitem", { name: moreText.tidy })).toHaveAttribute("aria-disabled", "true");
    for (const name of [moreText.fullScreen, moreText.dataFolder, moreText.whatsNew, moreText.manual, moreText.update.check, moreText.feedback, moreText.about, moreText.quit])
      expect(within(menu).getByRole("menuitem", { name })).toBeInTheDocument();
    for (const name of [moreText.thumbnails, moreText.details, moreText.thumbnailsBottom])
      expect(within(menu).getByRole("menuitemcheckbox", { name })).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");

    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    await waitFor(() => expect(useAlbumStore.getState().status).not.toBeNull());
    await choose(moreText.rescan);
    await waitFor(() => expect(fake.calls.some((c) => c.command === "album_rescan")).toBe(true));
    await choose(moreText.shortcuts);
    expect(await screen.findByRole("dialog", { name: shortcutsText.title })).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: shortcutsText.title })).not.toBeInTheDocument());
    await choose(moreText.tidy);
    expect(await screen.findByRole("dialog", { name: albumText.tidyTitle })).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await choose(moreText.fullScreen);
    await choose(moreText.dataFolder);
    await choose(moreText.update.check);
    await choose(moreText.manual);
    await choose(moreText.quit);
    for (const command of ["app_full_screen", "app_open_data_folder", "app_update_choose", "app_open_manual", "app_quit"])
      expect(fake.calls.some((c) => c.command === command), command).toBe(true);
    await choose(moreText.thumbnails, "menuitemcheckbox");
    await waitFor(() => expect(useSettingsStore.getState().settings?.["panel.grid_shown"]).toBe(false));
    await userEvent.click(more());
    expect(screen.getByRole("menuitemcheckbox", { name: moreText.thumbnails })).toHaveAttribute("aria-checked", "false");
    await userEvent.keyboard("{Escape}");
    await choose(moreText.closeFolder);
    await waitFor(() => expect(fake.calls.some((c) => c.command === "album_close")).toBe(true));
    await choose(moreText.about);
    const about = await screen.findByRole("dialog", { name: aboutText.title });
    expect(await within(about).findByText(aboutText.name("0.0.0-fake"))).toBeInTheDocument();
    await userEvent.click(within(about).getByRole("button", { name: aboutText.ok }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: aboutText.title })).not.toBeInTheDocument());
  });

  it("opens one of the last ten folders from Open recent, with folders not found off (issue 263)", async () => {
    const roots = Array.from({ length: 12 }, (_, i) => `D:\\Photos\\Trip${i}`);
    const fake = await shell({
      app_startup: (a) => ({
        ...(defaultHandlers.app_startup(a) as Awaited<ReturnType<FakeHandlers["app_startup"]>>),
        recent: roots.map((r, i) => recent(r, i !== 1)),
        settings: { ...defaultSettings, reopen_last: false },
      }),
    });
    await userEvent.click(more());
    await userEvent.click(screen.getByRole("menuitem", { name: moreText.openRecent }));
    const sub = await screen.findByRole("menu", { name: moreText.openRecent });
    const items = within(sub).getAllByRole("menuitem");
    expect(items.map((i) => i.textContent)).toEqual(roots.slice(0, 10));
    expect(items[1]).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(items[2]!);
    await waitFor(() => expect(opens(fake).map((o) => (o as { path: string }).path)).toEqual([roots[2]]));
  });

  it("turns Open recent off while no folder has been opened", async () => {
    await shell({
      app_startup: (a) => ({
        ...(defaultHandlers.app_startup(a) as Awaited<ReturnType<FakeHandlers["app_startup"]>>),
        recent: [],
        settings: { ...defaultSettings, reopen_last: false },
      }),
    });
    await userEvent.click(more());
    expect(screen.getByRole("menuitem", { name: moreText.openRecent })).toHaveAttribute("aria-disabled", "true");
  });

  it("handles every key the menu bar's accelerators did, also while typing (issue 197)", async () => {
    const fake = await shell({ app_pick_folder: () => null });
    act(() => fake.emit("open_folder", { path: "D:\\Trip", photo: null }));
    await waitFor(() => expect(useAlbumStore.getState().status).not.toBeNull());
    const called = (command: string) => fake.calls.some((c) => c.command === command);
    await userEvent.keyboard("{F11}");
    expect(called("app_full_screen")).toBe(true);
    await userEvent.keyboard("{F2}");
    expect(called("app_open_feedback")).toBe(true);
    await userEvent.keyboard("{Control>}o{/Control}");
    await waitFor(() => expect(called("app_pick_folder")).toBe(true));
    await userEvent.keyboard("{Control>}q{/Control}");
    expect(called("app_quit")).toBe(true);
    await userEvent.keyboard("{F1}");
    const about = await screen.findByRole("dialog", { name: aboutText.title });
    await userEvent.click(within(about).getByRole("button", { name: aboutText.ok }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: aboutText.title })).toBeNull());
    // Ctrl+W from inside a text field closes the album.
    const box = document.createElement("input");
    document.body.append(box);
    try {
      box.focus();
      await userEvent.keyboard("{Control>}w{/Control}");
      await waitFor(() => expect(called("album_close")).toBe(true));
    } finally {
      box.remove();
    }
  });

  it("opens Settings from the gear, with or without an album", async () => {
    const user = userEvent.setup();
    await shell();
    await user.click(screen.getByRole("button", { name: settingsText.open }));
    expect(await screen.findByRole("dialog", { name: settingsText.title })).toBeInTheDocument();
  });
});
