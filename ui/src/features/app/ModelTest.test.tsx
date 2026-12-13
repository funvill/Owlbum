import { beforeEach, expect, it } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../api";
import type { PhotoTags } from "../../api/bindings/PhotoTags";
import { createFakeApi } from "../../api/fake";
import { fakeStatus } from "../../api/fake/album";
import { taggingSettingsText as t } from "../../text/app";
import { useAlbumStore } from "../album";
import { resetRegenerate } from "../details/regenerate";
import { resetGrid, useGridStore } from "../grid";
import { ModelTest } from "./ModelTest";

const result: PhotoTags = {
  state: "done", colour: null, taggers: [{
    id: "keywords", name: "Words", state: "done", description: null, written_by: "CLIP base",
    labels: ["lake"], objects: [], error: null, can_regenerate: true, waiting_for: null,
  }],
};

beforeEach(() => {
  resetGrid();
  resetRegenerate();
  useAlbumStore.setState({ status: fakeStatus("C:/test-album") });
  useGridStore.setState({ current: { id: 7, index: 0 } as NonNullable<ReturnType<typeof useGridStore.getState>["current"]> });
});

it("runs only the chosen output on the current photo without starting the album", async () => {
  const user = userEvent.setup();
  const fake = createFakeApi({ tagging_rerun: () => result });
  setApi(fake);
  render(<ModelTest tagger="keywords" name="Words" unavailable={null} />);
  expect(screen.getByText(t.modelTest.effect)).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: t.program.testLabel("Words") }));
  expect(await screen.findByText("lake")).toBeInTheDocument();
  expect(screen.getByText(t.modelTest.saved)).toBeInTheDocument();
  expect(fake.calls.map((c) => ({ command: c.command, args: c.args }))).toEqual([{ command: "tagging_rerun", args: { id: 7, tagger: "keywords" } }]);
});

it("explains why a model cannot be tested yet", async () => {
  const user = userEvent.setup();
  const fake = createFakeApi();
  setApi(fake);
  render(<ModelTest tagger="keywords" name="Words" unavailable={t.modelTest.unavailable} />);
  const button = screen.getByRole("button", { name: t.program.testLabel("Words") });
  expect(button).toHaveAttribute("aria-disabled", "true");
  await user.click(button);
  expect(fake.calls).toEqual([]);
});

it("reports a successful test when the saved result has no content", async () => {
  const user = userEvent.setup();
  setApi(createFakeApi({ tagging_rerun: () => ({ state: "done", colour: null, taggers: [] }) }));
  render(<ModelTest tagger="keywords" name="Words" unavailable={null} />);
  await user.click(screen.getByRole("button", { name: t.program.testLabel("Words") }));
  expect(await screen.findByText(t.modelTest.empty)).toBeInTheDocument();
  expect(screen.getByText(t.modelTest.saved)).toBeInTheDocument();
});

it("does not show the result after another album opens", async () => {
  const user = userEvent.setup();
  let finish!: (tags: PhotoTags) => void;
  const fake = createFakeApi({ tagging_rerun: () => new Promise<PhotoTags>((resolve) => { finish = resolve; }) });
  setApi(fake);
  render(<ModelTest tagger="keywords" name="Words" unavailable={null} />);
  await user.click(screen.getByRole("button", { name: t.program.testLabel("Words") }));
  act(() => useAlbumStore.setState({ status: fakeStatus("C:/another-album") }));
  await act(async () => finish(result));
  await waitFor(() => expect(screen.queryByText("lake")).toBeNull());
});
