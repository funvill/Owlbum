import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { setApi } from "../../api";
import { createFakeApi, type FakeApi } from "../../api/fake";
import { facesText as f } from "../../text/faces";
import { previewText as t } from "../../text/preview";
import type { ShownBox } from "./BoxCard";
import { FACES } from "./boxState";
import { BoxCorrections } from "./BoxCorrections";

const region = { id: 4, label: "owl", score: 0.87, x: 0.1, y: 0.2, w: 0.3, h: 0.4 };
let fake: FakeApi;
const clear = vi.fn();
const regenerate = vi.fn();
const pin = vi.fn();
const drawn = vi.fn();

beforeEach(() => {
  fake = createFakeApi();
  setApi(fake);
  clear.mockClear();
  regenerate.mockClear();
});

const show = (over: Partial<ShownBox> = {}, editable = true) =>
  render(<BoxCorrections photo={7} active={{ ...region, tagger: "objects", ...over }} editable={editable} onDrawn={drawn}
    foundBy="Objects" looking={false} onRegenerate={regenerate} onPointerEnter={vi.fn()} onPointerLeave={vi.fn()} pinned={false} onPin={pin}
    plan={null} clear={clear} view={{ zoom: 1, x: 0, y: 0 }} fitted={{ width: 100, height: 100 }} />);
const changes = () => fake.calls.filter((call) => call.command === "photo_object_box").map((call) => call.args);
const press = (name: string) => userEvent.click(screen.getByRole("button", { name }));

it("says what the box is, and takes a wrong one away", async () => {
  show();
  expect(screen.getByRole("group", { name: t.boxCard("owl") })).toHaveTextContent(t.foundBy("Objects", 87));
  await press(t.wrong);
  await waitFor(() => expect(clear).toHaveBeenCalledOnce());
  expect(changes()).toEqual([{ id: 7, region, change: { kind: "remove" } }]);
});

it("marks a box as correct, and takes that back", async () => {
  const { unmount } = show();
  await userEvent.click(screen.getByRole("checkbox", { name: t.correct }));
  await waitFor(() => expect(clear).toHaveBeenCalledOnce());
  unmount();
  show({ checked: true, source: "objects", tagger: "person" });
  expect(screen.getByRole("checkbox", { name: t.correct })).toBeChecked();
  await userEvent.click(screen.getByRole("checkbox", { name: t.correct }));
  await waitFor(() => expect(changes()).toHaveLength(2));
  expect(changes().map((c) => (c as { change: unknown }).change)).toEqual([{ kind: "confirm" }, { kind: "unconfirm" }]);
});

it("looks at the photo again, and renames", async () => {
  show();
  await press(t.lookAgain);
  expect(regenerate).toHaveBeenCalledOnce();
  await press(t.renameBox);
  await userEvent.clear(screen.getByRole("textbox", { name: t.boxName }));
  await userEvent.type(screen.getByRole("textbox", { name: t.boxName }), "barn owl");
  await press(t.saveBox);
  await waitFor(() => expect(changes()).toEqual([
    { id: 7, region, change: { kind: "update", label: "barn owl", x: 0.1, y: 0.2, w: 0.3, h: 0.4 } },
  ]));
});

it("has nothing to check on a box a person drew, and no buttons in a view-only album", () => {
  const { unmount } = show({ checked: true, tagger: "person" });
  expect(screen.queryByRole("checkbox")).toBeNull();
  expect(screen.getByRole("button", { name: t.removeBox })).toBeInTheDocument();
  unmount();
  show({}, false);
  expect(screen.getByText("owl")).toBeInTheDocument();
  expect(screen.queryByRole("button")).toBeNull();
});

const faceCalls = () => fake.calls.filter((call) => call.command === "photo_face").map((call) => (call.args as { change: unknown }).change);

it("names a face: typed, or picked from the album's people (issue 338)", async () => {
  fake.handle("photo_face_people", () => [{ name: "Ada Lovelace", count: 3, percent: 25 }, { name: "Bo", count: 1, percent: null }]);
  const { unmount } = show({ label: "", tagger: FACES, source: "faces" });
  const name = screen.getByRole("textbox", { name: f.whoIsThis });
  expect(screen.getByRole("button", { name: f.saveName })).toHaveAttribute("aria-disabled", "true");
  await userEvent.type(name, "  Chloë {Enter}");
  // The card stays open while it has focus.
  expect(pin).toHaveBeenCalled();
  await waitFor(() => expect(faceCalls()).toEqual([{ kind: "name", name: "Chloë" }]));
  expect(clear).toHaveBeenCalled();
  unmount();

  show({ label: "", tagger: FACES, source: "faces" });
  await userEvent.type(screen.getByRole("textbox", { name: f.whoIsThis }), "lov");
  expect(screen.queryByRole("button", { name: "Bo" })).toBeNull();
  await press(f.nameSure("Ada Lovelace", 25));
  await waitFor(() => expect(faceCalls()).toHaveLength(2));
  expect(faceCalls()[1]).toEqual({ kind: "name", name: "Ada Lovelace" });
});

it("takes a face away, or its name, and leaves the file's own faces alone", async () => {
  const first = show({ label: "", tagger: FACES, source: "faces" });
  await press(t.notAFace);
  await waitFor(() => expect(faceCalls()).toEqual([{ kind: "not_a_face" }]));
  first.unmount();
  const second = show({ label: "Ada", checked: true, tagger: FACES, source: "faces" });
  expect(screen.getByText(t.namedByYou)).toBeInTheDocument();
  expect(screen.queryByRole("textbox")).toBeNull();
  await press(t.unnameFace("Ada"));
  await waitFor(() => expect(faceCalls()).toHaveLength(2));
  second.unmount();
  show({ label: "Ada", tagger: FACES });
  const card = screen.getByRole("group", { name: t.boxCard("Ada") });
  expect(within(card).getByText(t.faceFromFile)).toBeInTheDocument();
  expect(within(card).queryByRole("button")).toBeNull();
});
