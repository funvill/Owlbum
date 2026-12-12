import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../api";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import type { PhotoTags } from "../../api/bindings/PhotoTags";
import type { TaggerTags } from "../../api/bindings/TaggerTags";
import type { Query } from "../../api/bindings/QueryShape";
import { appError, createFakeApi, type FakeApi } from "../../api/fake";
import { fakeStatus } from "../../api/fake/album";
import { fakeDetail } from "../../api/fake/photo";
import { idleProgress } from "../../api/fake/tagging";
import { defaultQuery } from "../../api/query";
import { Toasts, useToasts } from "../../controls";
import { taggerSectionText as t } from "../../text/details";
import { useAlbumStore } from "../album";
import { resetTagging, useTaggingStore } from "../album/tagging";
import { resetGrid, useGridStore } from "../grid";
import { resetRegenerate, useRegenerateStore } from "./regenerate";
import { TaggerSection } from "./TaggerSection";

/** The section of the describe tagger, which in these tests also has keywords. */
const section = (over: Partial<TaggerTags> = {}): TaggerTags => ({
  id: "describe",
  name: "Description",
  state: "done",
  description: "A dog running along a sandy beach.",
  written_by: "Florence-2 base",
  labels: ["beach", "dog"],
  objects: [
    { label: "dog", count: 1 },
    { label: "person", count: 2 },
  ],
  error: null,
  can_regenerate: true,
  waiting_for: null,
  ...over,
});

const tags = (over: Partial<TaggerTags> = {}): PhotoTags => ({
  state: "done",
  colour: null,
  taggers: [section(over)],
});

const detail = (over: Partial<TaggerTags> = {}, revision = 1): PhotoDetail =>
  fakeDetail(7, { tags: tags(over), revision });

let fake: FakeApi;
let queries: Query[];

function show(d: PhotoDetail, disabledReason: string | null = null, tagger = "describe") {
  return render(
    <>
      <TaggerSection detail={d} tagger={tagger} disabledReason={disabledReason} />
      <Toasts />
    </>,
  );
}

beforeEach(() => {
  resetGrid();
  resetTagging();
  resetRegenerate();
  useToasts.setState({ toasts: [] });
  fake = createFakeApi();
  setApi(fake);
  useAlbumStore.setState({ status: fakeStatus("C:\\Photos") });
  queries = [];
  useGridStore.setState({
    query: defaultQuery(),
    setQuery: (q: Query) => {
      queries.push(q);
      useGridStore.setState({ query: q });
    },
  });
});

afterEach(() => resetGrid());

describe("A tagger's section", () => {
  it("shows nothing for a tagger with no entry", () => {
    const { container } = show(detail(), null, "keywords");
    expect(container.querySelector(".ow-tagger")).toBeNull();
  });

  it("shows the description, labels and objects with counts", () => {
    show(detail());
    expect(screen.getByText("A dog running along a sandy beach.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "beach" })).toHaveAttribute("aria-pressed", "false");
    expect(screen.getAllByRole("button", { name: "dog" })).toHaveLength(2);
    expect(screen.getByRole("button", { name: "person ×2" })).toBeInTheDocument();
    // One row of chips: the keywords, then the objects.
    expect(document.querySelectorAll(".ow-tagger__chips")).toHaveLength(1);
    expect(screen.queryByText(t.notWorking)).toBeNull();
  });

  it("copies the description with the copy button beside it, with a toast", async () => {
    const user = userEvent.setup();
    show(detail());
    await user.click(screen.getByRole("button", { name: "Copy Description" }));
    await waitFor(() =>
      expect(fake.calls.filter((c) => c.command === "file_copy_text")).toEqual([
        { command: "file_copy_text", args: { content: "A dog running along a sandy beach." } },
      ]),
    );
    expect(await screen.findByText("Description copied")).toBeInTheDocument();
  });

  it("shows a classifier's labels as keyword chips that filter across taggers (issue 239)", async () => {
    const user = userEvent.setup();
    show(
      detail({ id: "t-1", name: "Birds", description: null, objects: [], labels: ["northern flicker"] }),
      null,
      "t-1",
    );
    await user.click(screen.getByRole("button", { name: "northern flicker" }));
    expect(queries.at(-1)?.filter.tags).toEqual([{ kind: "keyword", value: "northern flicker" }]);
  });

  it("says not looked at yet, or waits for the chosen model under other results", () => {
    const { unmount } = show(
      detail({ state: "waiting", description: null, labels: [], objects: [], can_regenerate: false }),
    );
    expect(screen.getByText(t.notLookedAt)).toBeInTheDocument();
    unmount();
    show(detail({ state: "waiting", waiting_for: "Florence-2 large", can_regenerate: false }));
    expect(screen.getByText(t.waitingFor("Florence-2 large"))).toBeInTheDocument();
    expect(screen.getByText("A dog running along a sandy beach.")).toBeInTheDocument();
    expect(screen.queryByText(t.notLookedAt)).toBeNull();
  });

  it("says it couldn't look, with Try again, and keeps the part that worked", async () => {
    const user = userEvent.setup();
    show(detail({ state: "failed", description: null, objects: [], error: "The model refused it.", can_regenerate: false }));
    expect(screen.getByText(t.couldNotLook)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "beach" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.tryAgain }));
    expect(fake.calls.map((c) => c.command)).toContain("tagging_retry_failed");
  });

  it("shows the not-working note in the section of the tagger that is not working", () => {
    useTaggingStore.setState({ progress: { ...idleProgress, total: 3, not_working: ["keywords"] } });
    const { unmount } = show(detail());
    expect(screen.queryByText(t.notWorking)).toBeNull();
    unmount();
    useTaggingStore.setState({ progress: { ...idleProgress, total: 3, not_working: ["describe"] } });
    show(detail());
    expect(screen.getByText(t.notWorking)).toBeInTheDocument();
  });

  it("toggles a keyword or object filter from its chip", async () => {
    const user = userEvent.setup();
    show(detail());
    await user.click(screen.getByRole("button", { name: "beach" }));
    expect(queries.at(-1)?.filter.tags).toEqual([{ kind: "keyword", value: "beach" }]);
    expect(screen.getByRole("button", { name: "beach" })).toHaveAttribute("aria-pressed", "true");
    await user.click(screen.getByRole("button", { name: "person ×2" }));
    expect(queries.at(-1)?.filter.tags).toEqual([
      { kind: "keyword", value: "beach" },
      { kind: "object", value: "person" },
    ]);
    await user.click(screen.getByRole("button", { name: "beach" }));
    await user.click(screen.getByRole("button", { name: "person ×2" }));
    expect(queries.at(-1)?.filter.tags).toBeUndefined();
    expect(screen.getByRole("button", { name: "beach" })).toHaveAttribute("aria-pressed", "false");
  });

  it("regenerates: busy text that lasts, one request per photo, and the reply replaces the tags", async () => {
    const user = userEvent.setup();
    let finish!: (v: PhotoTags) => void;
    fake.handle("tagging_regenerate", () => new Promise<PhotoTags>((res) => (finish = res)));
    const { unmount } = show(detail());
    await user.click(screen.getByRole("button", { name: t.regenerateLabel }));
    expect(screen.getByRole("button", { name: t.regenerateLabel })).toHaveTextContent(t.regenerating);
    expect(screen.getByRole("button", { name: t.regenerateLabel })).toHaveAttribute("aria-busy", "true");
    // Shown again later (another photo, the panel closed): still busy.
    unmount();
    show(detail());
    expect(screen.getByRole("button", { name: t.regenerateLabel })).toHaveTextContent(t.regenerating);
    await user.click(screen.getByRole("button", { name: t.regenerateLabel }));
    expect(fake.calls.filter((c) => c.command === "tagging_regenerate")).toEqual([
      { command: "tagging_regenerate", args: { id: 7, tagger: "describe" } },
    ]);
    await act(async () => finish(tags({ description: "Another look at the beach." })));
    expect(await screen.findByText("Another look at the beach.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: t.regenerateLabel })).toHaveTextContent(t.regenerate);
  });

  it("raises a toast when Regenerate fails, and keeps the old sentence", async () => {
    const user = userEvent.setup();
    fake.handle("tagging_regenerate", () => {
      throw appError("tagging_timeout", "Florence-2 base took too long. Try again.");
    });
    show(detail());
    await user.click(screen.getByRole("button", { name: t.regenerateLabel }));
    await waitFor(() =>
      expect(useToasts.getState().toasts.map((x) => x.message)).toEqual(["Florence-2 base took too long. Try again."]),
    );
    expect(screen.getByText("A dog running along a sandy beach.")).toBeInTheDocument();
  });

  it("drops the reply when another album was opened meanwhile", async () => {
    const user = userEvent.setup();
    let fail!: (e: unknown) => void;
    fake.handle("tagging_regenerate", () => new Promise<PhotoTags>((_, rej) => (fail = rej)));
    show(detail());
    await user.click(screen.getByRole("button", { name: t.regenerateLabel }));
    useAlbumStore.setState({ status: fakeStatus("D:\\Other") });
    await act(async () => fail(appError("tagging_stopped", "Tagging stopped.")));
    await waitFor(() => expect(useRegenerateStore.getState().busy).toEqual([]));
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("disables Regenerate in a view-only album, with the banner's first sentence", () => {
    show(detail({ can_regenerate: false }), "View only: this folder can't be written to.");
    const button = screen.getByRole("button", { name: t.regenerateLabel });
    expect(button).toHaveAttribute("aria-disabled", "true");
  });

  it("draws Regenerate with its icon as well as its word", () => {
    show(detail());
    const button = screen.getByRole("button", { name: t.regenerateLabel });
    expect(button.querySelector("svg")).not.toBeNull();
    expect(button).toHaveTextContent(t.regenerate);
  });

  it("asks for nothing by itself (no polling)", () => {
    vi.useFakeTimers();
    try {
      show(detail());
      vi.advanceTimersByTime(60_000);
      expect(fake.calls).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });
});


it("explains the model recorded on a generated label result", async () => {
  const user = userEvent.setup();
  show(detail({ description: null, objects: [], written_by: "CLIP base" }));
  const info = screen.getByRole("button", { name: t.infoLabel("Description") });
  await user.click(info);
  expect(screen.getByRole("dialog", { name: t.infoTitle })).toHaveTextContent("CLIP base");
  expect(fake.calls).toEqual([]);
  await user.keyboard("{Escape}");
  expect(info).toHaveFocus();
});

it("forces regeneration of labels and objects through the full-run command", async () => {
  const user = userEvent.setup();
  show(detail({ description: null, objects: [], written_by: "CLIP base" }));
  fake.handle("tagging_rerun", () => tags({ description: null, objects: [], labels: ["sea"], written_by: "CLIP base" }));
  await user.click(screen.getByRole("button", { name: t.regenerateTagsLabel }));
  expect(await screen.findByRole("button", { name: "sea" })).toBeInTheDocument();
  expect(fake.calls.filter((c) => c.command === "tagging_rerun")).toEqual([{ command: "tagging_rerun", args: { id: 7, tagger: "describe" } }]);
});
