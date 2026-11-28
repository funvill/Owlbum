import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setApi } from "../../api";
import { createFakeApi, type FakeApi } from "../../api/fake";
import { defaultSettings } from "../../api/fake/app";
import { fakePlan } from "../../api/fake/edit";
import { createQueryFake, type FakePhoto } from "../../api/fake/query";
import { handlerGaps, row as keyRow } from "../../keys";
import { useSettingsStore } from "../app";
import { Review } from "../album/Review";
import { resetGrid, useGridStore } from "../grid";
import { resetImageCache, type ImageCache, type Load } from "../preview";
import { resetFullScreen, useFullScreenStore } from "./fullScreen";
import { SLIDESHOW_KEY_IDS, slideshowKeyHandlers } from "./Slideshow";
import { resetSlideshow, startSlideshow, useSlideshowStore } from "./slideshowState";
import { resetViewer } from "./store";

// The slideshow (owner's feedback, issue 225; docs/04-browsing.md, "Slideshow").

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

let fake: FakeApi;
let cache: ImageCache;
const grid = () => useGridStore.getState();

function photos(n: number, change: (p: FakePhoto) => FakePhoto = (p) => p): FakePhoto[] {
  return Array.from({ length: n }, (_, i) =>
    change({ id: i + 1, rel_path: `day/p${i + 1}.jpg`, width: 4000, height: 2000 }),
  );
}

function fakeLoader(): Load {
  return { done: new Promise<void>(() => {}), cancel: () => {} };
}

function setup(list: FakePhoto[] = photos(4)) {
  const album = createQueryFake(list);
  fake = createFakeApi({ ...album.handlers });
  setApi(fake);
}

/** Renders the review screen with photo `id` current, and starts the slideshow. */
async function start(id: number) {
  render(<Review busy={() => false} />);
  await waitFor(() => expect(grid().result?.count).toBeGreaterThan(0));
  act(() => grid().setSelection({ current: { id, index: id - 1 }, anchor: { id, index: id - 1 }, selection: [id] }));
  act(() => {
    expect(startSlideshow()).toBe(true);
  });
  await waitFor(() => expect(show().querySelector(".ow-zoom img")).not.toBeNull());
}

const show = () => screen.getByRole("dialog");
const press = (key: string) => fireEvent.keyDown(document.activeElement ?? document.body, { key });
const images = () => [...show().querySelectorAll(".ow-zoom img")].map((i) => i.getAttribute("src"));
const caption = () => show().querySelector<HTMLElement>(".ow-slideshow__caption")!;

beforeEach(() => {
  resetGrid();
  resetViewer();
  resetSlideshow();
  resetFullScreen();
  cache = resetImageCache(fakeLoader);
  useSettingsStore.setState({ settings: { ...defaultSettings, "slideshow.interval": 3 }, error: null });
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  setup();
});

afterEach(() => {
  vi.useRealTimers();
  resetGrid();
  resetViewer();
  resetSlideshow();
  vi.unstubAllGlobals();
});

describe("Slideshow", () => {
  it("shows the current photo over the window, with a caption naming it and its place", async () => {
    await start(2);
    expect(show()).toHaveClass("ow-slideshow");
    expect(show()).toHaveAccessibleName("p2.jpg");
    expect(within(caption()).getByText("p2.jpg")).toBeInTheDocument();
    expect(within(caption()).getByText("2 / 4")).toBeInTheDocument();
    expect(images().every((s) => s!.includes("tk-2"))).toBe(true);
    // No viewer bar, buttons or player: the photo alone.
    expect(within(show()).queryAllByRole("button")).toHaveLength(0);
  });

  it("steps with Left and Right, going round at both ends", async () => {
    await start(4);
    press("ArrowRight");
    await waitFor(() => expect(show()).toHaveAccessibleName("p1.jpg"));
    press("ArrowLeft");
    await waitFor(() => expect(show()).toHaveAccessibleName("p4.jpg"));
    press("ArrowLeft");
    await waitFor(() => expect(show()).toHaveAccessibleName("p3.jpg"));
    expect(grid().current?.id).toBe(3);
  });

  it("moves on after the interval from Settings, and Space pauses and resumes", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    await start(1);
    await act(async () => {
      vi.advanceTimersByTime(3000);
    });
    await waitFor(() => expect(show()).toHaveAccessibleName("p2.jpg"));
    press(" ");
    expect(useSlideshowStore.getState().paused).toBe(true);
    expect(within(caption()).getByText("Paused")).toBeInTheDocument();
    await act(async () => {
      vi.advanceTimersByTime(9000);
    });
    expect(show()).toHaveAccessibleName("p2.jpg");
    press(" ");
    await act(async () => {
      vi.advanceTimersByTime(3000);
    });
    await waitFor(() => expect(show()).toHaveAccessibleName("p3.jpg"));
  });

  it("fades the caption after a moment on each photo", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    await start(1);
    expect(caption()).not.toHaveClass("ow-slideshow__caption--away");
    await act(async () => {
      vi.advanceTimersByTime(2600);
    });
    expect(caption()).toHaveClass("ow-slideshow__caption--away");
    press("ArrowRight");
    await waitFor(() => expect(caption()).not.toHaveClass("ow-slideshow__caption--away"));
  });

  it("shows a photo with its edit applied", async () => {
    setup(photos(3, (p) => (p.id === 2 ? { ...p, edit_plan: fakePlan(4032, 3024, 90) } : p)));
    await start(2);
    expect(show().querySelector("[data-edit-key]")).not.toBeNull();
  });

  it("shows a video's poster with no player and no play button", async () => {
    setup(photos(3, (p) => (p.id === 2 ? { ...p, kind: "video", duration_ms: 4000 } : p)));
    await start(2);
    expect(show().querySelector("video")).toBeNull();
    expect(within(show()).queryByRole("button")).toBeNull();
    expect(images().some((s) => s!.includes("tk-2"))).toBe(true);
  });

  it("decodes the next pictures ahead in the preview's cache", async () => {
    const want = vi.spyOn(cache, "want");
    await start(1);
    const urls = want.mock.lastCall![0].map((w) => w.url);
    expect(urls[0]).toMatch(/tk-1\/m$/);
    expect(urls[1]).toMatch(/tk-2\/m$/);
  });

  it("Esc ends the slideshow and leaves full screen; the photo shown stays current", async () => {
    useFullScreenStore.setState({ step: "slideshow" });
    await start(1);
    press("ArrowRight");
    await waitFor(() => expect(show()).toHaveAccessibleName("p2.jpg"));
    press("Escape");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(useFullScreenStore.getState().step).toBe("window");
    expect(fake.calls.filter((c) => c.command === "app_full_screen").map((c) => c.args)).toEqual([{ on: false }]);
    expect(grid().current?.id).toBe(2);
    expect(grid().selection).toEqual([2]);
  });

  it("does not start with an empty result", async () => {
    setup([]);
    render(<Review busy={() => false} />);
    await act(async () => {});
    expect(startSlideshow()).toBe(false);
    expect(useSlideshowStore.getState().open).toBe(false);
  });

  it("has a handler for each of its rows", () => {
    const rows = SLIDESHOW_KEY_IDS.map((id) => keyRow(id));
    expect(handlerGaps(slideshowKeyHandlers(), rows)).toEqual({ missing: [], unknown: [] });
  });
});
