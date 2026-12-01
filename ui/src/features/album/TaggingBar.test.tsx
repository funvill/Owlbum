import { beforeEach, describe, expect, it } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../api";
import type { TaggingProgress } from "../../api/bindings/TaggingProgress";
import { appError, createFakeApi, type FakeApi } from "../../api/fake";
import { fakeStatus } from "../../api/fake/album";
import { idleProgress } from "../../api/fake/tagging";
import { Toasts, useToasts } from "../../controls";
import { taggingBarText as t } from "../../text/album";
import { useSettingsOpen } from "../app/settingsOpen";
import { useAlbumStore } from "./session";
import { TaggingBar } from "./TaggingBar";
import { resetTagging, setTaggingClock } from "./tagging";

const p = (over: Partial<TaggingProgress>): TaggingProgress => ({ ...idleProgress, ...over });

async function show(start: TaggingProgress, open = true): Promise<FakeApi> {
  const fake = createFakeApi({ tagging_status: () => start });
  setApi(fake);
  useAlbumStore.setState({ status: open ? fakeStatus("C:\\Photos") : null });
  render(
    <>
      <TaggingBar />
      <Toasts />
    </>,
  );
  await waitFor(() => expect(fake.calls.some((c) => c.command === "tagging_status")).toBe(true));
  await act(async () => {});
  return fake;
}

const commands = (fake: FakeApi) =>
  fake.calls.map((c) => c.command).filter((c) => c !== "tagging_status" && c !== "tagging_models");

beforeEach(() => {
  resetTagging();
  useToasts.setState({ toasts: [] });
  useSettingsOpen.setState({ open: false, section: null });
});

describe("the tagging bar", () => {
  it("shows nothing when total is 0, or with no album open", async () => {
    await show(p({ total: 0, running: true }));
    expect(screen.queryByRole("progressbar")).toBeNull();
    resetTagging();
    document.body.innerHTML = "";
    await show(p({ total: 10, running: true }), false);
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  it("shows the bar, the count with grouping, the failures and Pause while running", async () => {
    const user = userEvent.setup();
    const fake = await show(p({ total: 2140, done: 1201, failed: 3, running: true }));
    const bar = screen.getByRole("progressbar", { name: t.label });
    expect(bar).toHaveAttribute("aria-valuenow", "1204");
    expect(bar).toHaveAttribute("aria-valuemax", "2140");
    expect(screen.getByText("Tagging 1,204 of 2,140 · 3 failed")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.pause }));
    expect(fake.calls.filter((c) => c.command === "tagging_pause").map((c) => c.args)).toEqual([{ paused: true }]);
    // The page does not guess: the bar changes with the next event.
    expect(screen.getByRole("button", { name: t.pause })).toBeInTheDocument();
    act(() => fake.emit("tagging_progress", p({ total: 2140, done: 1201, failed: 0, paused: true })));
    expect(screen.getByText("Tagging 1,201 of 2,140 · paused")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.resume }));
    expect(fake.calls.filter((c) => c.command === "tagging_pause").map((c) => c.args)).toEqual([
      { paused: true },
      { paused: false },
    ]);
  });

  it("says tagging stopped, with Try again", async () => {
    const user = userEvent.setup();
    const fake = await show(p({ total: 10, problem: "The database could not be written." }));
    expect(screen.getByText("Tagging stopped: The database could not be written.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.tryAgain }));
    expect(commands(fake)).toEqual(["tagging_restart"]);
  });

  it("says tagging is not working, with Settings and Try again", async () => {
    const user = userEvent.setup();
    const fake = await show(p({ total: 10, not_working: ["describe"] }));
    expect(screen.getByText(t.notWorking)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.settings }));
    expect(useSettingsOpen.getState()).toEqual({ open: true, section: "tagging" });
    await user.click(screen.getByRole("button", { name: t.tryAgain }));
    expect(commands(fake)).toEqual(["tagging_restart"]);
  });

  it("shows the runtime that would not start as not working", async () => {
    await show(
      p({
        total: 10,
        not_working: ["describe", "keywords"],
        problem: "The model runtime would not start: onnxruntime.dll was not found",
      }),
    );
    expect(screen.getByText(/The model runtime would not start/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: t.tryAgain })).toBeInTheDocument();
  });

  it("offers to download a missing runtime, and fetches it only when asked", async () => {
    const user = userEvent.setup();
    const missing = p({
      total: 10,
      not_working: ["describe", "keywords"],
      problem: "The model runtime would not start: onnxruntime.dll was not found",
      runtime_missing: true,
    });
    const fake = await show(missing);
    expect(screen.getByText(t.runtimeMissing)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: t.dismiss })).toBeNull();
    expect(commands(fake)).toEqual([]);
    await user.click(screen.getByRole("button", { name: t.download }));
    expect(commands(fake)).toEqual(["tagging_runtime_download"]);
    // Progress, with Cancel.
    act(() => fake.emit("runtime_download_progress", { received: 3_200_000, total: 6_400_000, error: null, finished: false }));
    const bar = screen.getByRole("progressbar", { name: t.downloadingRuntime });
    expect(bar).toHaveAttribute("aria-valuenow", "3200000");
    expect(screen.getByText("Downloading ONNX Runtime: 3.2 MB of 6.4 MB")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.cancel }));
    expect(commands(fake)).toEqual(["tagging_runtime_download", "tagging_runtime_download_cancel"]);
    expect(screen.getByRole("button", { name: t.download })).toBeInTheDocument();
    // A failure says why and offers it again.
    await user.click(screen.getByRole("button", { name: t.download }));
    act(() =>
      fake.emit("runtime_download_progress", {
        received: 0,
        total: 6_400_000,
        error: "Couldn't download the model runtime: Couldn't reach NuGet.",
        finished: true,
      }),
    );
    expect(screen.getByText("Couldn't download the model runtime: Couldn't reach NuGet.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: t.download })).toBeInTheDocument();
    // Once it is in place the runtime starts again and the bar moves on.
    act(() => fake.emit("tagging_progress", p({ total: 10, running: true })));
    expect(screen.getByRole("progressbar", { name: t.label })).toBeInTheDocument();
  });

  it("offers to download a missing runtime while Local programs keep tagging", async () => {
    const user = userEvent.setup();
    const fake = await show(
      p({ total: 10, done: 2, started: true, running: true, not_working: ["keywords"], runtime_missing: true }),
    );
    expect(screen.getByText(t.runtimeMissingSome)).toBeInTheDocument();
    expect(screen.getByText(t.runtimeMissingSome).closest(".ow-tagging-bar")).toHaveAttribute(
      "aria-description",
      t.about.runtimeMissingSome,
    );
    expect(commands(fake)).toEqual([]);
    // The Local programs are tagging, so the bar can be hidden as while it shows progress.
    expect(screen.getByRole("button", { name: t.dismiss })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.download }));
    expect(commands(fake)).toEqual(["tagging_runtime_download"]);
    expect(screen.getByRole("progressbar", { name: t.downloadingRuntime })).toBeInTheDocument();
    // Once it is in place the model taggers start again and the bar moves on.
    act(() => fake.emit("runtime_download_progress", { received: 6_400_000, total: 6_400_000, error: null, finished: true }));
    act(() => fake.emit("tagging_progress", p({ total: 10, done: 3, started: true, running: true })));
    expect(screen.getByRole("progressbar", { name: t.label })).toBeInTheDocument();
    expect(screen.queryByText(t.runtimeMissingSome)).toBeNull();
  });

  it("says how many photos could not be tagged, retries them, and closes until the counts change", async () => {
    const user = userEvent.setup();
    const fake = await show(p({ total: 10, done: 9, failed: 1 }));
    expect(screen.getByText("1 photo could not be tagged.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.retryFailed }));
    expect(commands(fake)).toEqual(["tagging_retry_failed"]);
    await user.click(screen.getByRole("button", { name: t.hide }));
    expect(screen.queryByText("1 photo could not be tagged.")).toBeNull();
    act(() => fake.emit("tagging_progress", p({ total: 11, done: 9, failed: 2 })));
    expect(screen.getByText("2 photos could not be tagged.")).toBeInTheDocument();
  });

  it("shows nothing when finished with nothing failed", async () => {
    await show(p({ total: 10, done: 10 }));
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("raises a toast when a button's command fails", async () => {
    const user = userEvent.setup();
    const fake = await show(p({ total: 10, done: 1, running: true }));
    fake.handle("tagging_pause", () => {
      throw appError("view_only", "View only: this folder can't be written to.");
    });
    await user.click(screen.getByRole("button", { name: t.pause }));
    await waitFor(() => expect(useToasts.getState().toasts.map((x) => x.message)).toEqual(["View only: this folder can't be written to."]));
  });

  it("shows the estimate after the count while it runs (issue 228)", async () => {
    let clock = 1_000_000;
    setTaggingClock(() => clock);
    const fake = await show(p({ total: 220, done: 2, running: true }));
    expect(screen.getByText("Tagging 2 of 220")).toBeInTheDocument();
    // 10 photos in 40 seconds, 208 left: 832 seconds, about 14 minutes.
    clock += 40_000;
    act(() => fake.emit("tagging_progress", p({ total: 220, done: 12, running: true })));
    expect(screen.getByText("Tagging 12 of 220 (estimate: 14 min)")).toBeInTheDocument();
    act(() => fake.emit("tagging_progress", p({ total: 220, done: 12, paused: true })));
    expect(screen.getByText("Tagging 12 of 220 · paused")).toBeInTheDocument();
  });

  it("says what it is and what it is doing, as its tooltip and description (issue 198)", async () => {
    let clock = 1_000_000;
    setTaggingClock(() => clock);
    const fake = await show(p({ total: 2000, done: 100, running: true }));
    // The chosen models' names are read when a run starts.
    await waitFor(() => expect(fake.calls.some((c) => c.command === "tagging_models")).toBe(true));
    const bar = screen.getByRole("progressbar", { name: t.label });
    await waitFor(() => expect(bar).toHaveAccessibleDescription(/^Photo tagging: (describing photos|finding keywords|tagging photos)/));
    expect(bar).toHaveAccessibleDescription(/100 of 2,000 done$/);
    // After 20 photos in 60 seconds, 1,880 are left: about 94 minutes, shown as 2 hours.
    clock += 60_000;
    act(() => fake.emit("tagging_progress", p({ total: 2000, done: 120, running: true })));
    expect(bar).toHaveAccessibleDescription(/120 of 2,000 done, about 2 hours left$/);
    act(() => fake.emit("tagging_progress", p({ total: 2000, done: 120, paused: true })));
    expect(screen.getByRole("progressbar")).toHaveAccessibleDescription(
      "Photo tagging is paused: 120 of 2,000 done. Resume to go on.",
    );
    act(() => fake.emit("tagging_progress", p({ total: 2000, done: 120, problem: "The disk is full." })));
    const line = screen.getByText(t.stopped("The disk is full.")).closest<HTMLElement>('[role="status"]')!;
    expect(line).toHaveAccessibleDescription("Photo tagging stopped by itself: The disk is full.");
    // Pointing at the bar shows the same words.
    await userEvent.hover(screen.getByText(t.stopped("The disk is full.")));
    expect(await screen.findByRole("tooltip")).toHaveTextContent("Photo tagging stopped by itself: The disk is full.");
  });
});

describe("the tooltip's list of parts", () => {
  it("joins two parts with and, three with a comma first, and names the species model (issue 239)", () => {
    expect(t.about.list([t.about.describing("A")])).toBe("describing photos with A");
    expect(t.about.list(["a", "b"])).toBe("a and b");
    expect(t.about.list(["a", "b", t.about.species("birds")])).toBe("a, b and naming species with birds");
  });

  it("waits for Start tagging, then shows the progress (issue 299)", async () => {
    const user = userEvent.setup();
    const fake = await show(p({ total: 2140, done: 1000, failed: 140 }));
    expect(screen.getByText("1,000 photos are not tagged yet.")).toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByText("1,000 photos are not tagged yet.").closest(".ow-tagging-bar")).toHaveAttribute(
      "aria-description",
      t.about.notStarted(1000),
    );
    await user.click(screen.getByRole("button", { name: t.start }));
    expect(commands(fake)).toEqual(["tagging_start"]);
    // Started while the folder is still read: the bar shows and waits.
    act(() => fake.emit("tagging_progress", p({ total: 2140, done: 1000, failed: 140, started: true })));
    expect(screen.getByRole("progressbar", { name: t.label })).toHaveAttribute("aria-valuenow", "1140");
    expect(screen.queryByRole("button", { name: t.start })).toBeNull();
    act(() => fake.emit("tagging_progress", p({ total: 2140, done: 1001, failed: 140, started: true, running: true })));
    expect(screen.getByRole("button", { name: t.pause })).toBeInTheDocument();
  });

  it("says one photo is not tagged yet", async () => {
    await show(p({ total: 3, done: 2 }));
    expect(screen.getByText("1 photo is not tagged yet.")).toBeInTheDocument();
  });

  it("dismisses the bar for this folder only, until Owlbum starts again (issue 299)", async () => {
    const user = userEvent.setup();
    const fake = await show(p({ total: 10 }));
    await user.click(screen.getByRole("button", { name: t.dismiss }));
    expect(screen.queryByRole("button", { name: t.start })).toBeNull();
    // Nothing was running, so nothing is paused.
    expect(commands(fake)).toEqual([]);
    act(() => fake.emit("tagging_progress", p({ total: 10, started: true, running: true })));
    expect(screen.queryByRole("progressbar")).toBeNull();
    // Another folder has its own bar.
    act(() => useAlbumStore.setState({ status: fakeStatus("D:/Other") }));
    act(() => fake.emit("tagging_progress", p({ total: 10 })));
    expect(screen.getByRole("button", { name: t.start })).toBeInTheDocument();
    act(() => useAlbumStore.setState({ status: fakeStatus("C:\\Photos") }));
    expect(screen.queryByRole("button", { name: t.start })).toBeNull();
  });

  it("pauses tagging when the running bar is dismissed (issue 299)", async () => {
    const user = userEvent.setup();
    const fake = await show(p({ total: 10, done: 2, started: true, running: true }));
    await user.click(screen.getByRole("button", { name: t.dismiss }));
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(fake.calls.filter((c) => c.command === "tagging_pause").map((c) => c.args)).toEqual([{ paused: true }]);
  });
});
