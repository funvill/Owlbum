import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it } from "vitest";
import { setApi } from "../../api";
import { createFakeApi, type FakeApi } from "../../api/fake";
import type { AlbumFace } from "../../api/bindings/AlbumFace";
import { useToasts } from "../../controls";
import { facesText as t } from "../../text/faces";
import { useGridStore } from "../grid";
import { FacesPage } from "./FacesPage";
import { openFaces, useFacesPage } from "./store";

let fake: FakeApi;
let faces: AlbumFace[];

const face = (id: number, over: Partial<AlbumFace> & { label?: string } = {}): AlbumFace => {
  const { label = "", ...rest } = over;
  return {
    photo: 100 + id, thumb_key: `key${id}`, width: 4000, height: 3000, guess: null, group: null,
    region: { id, label, score: 0.9, x: 0.1, y: 0.1, w: 0.1, h: 0.2, source: "faces", ...(label === "" ? {} : { checked: true }) },
    ...rest,
  };
};

beforeEach(() => {
  fake = createFakeApi();
  setApi(fake);
  faces = [
    face(1, { guess: { name: "Ada", percent: 61 } }),
    face(2, { guess: { name: "Ada", percent: 97 } }),
    face(3, { group: 0 }),
    face(4, { group: 0 }),
    face(5),
    face(6, { label: "Ada" }),
  ];
  fake.handle("album_faces", () => ({ faces, waiting: 0 }));
  fake.handle("photo_face_people", () => [{ name: "Ada", count: 3, percent: 12 }]);
  openFaces();
});
afterEach(() => act(() => useToasts.setState({ toasts: [] })));

const sent = () => fake.calls.filter((c) => c.command === "photo_faces").map((c) => c.args as { faces: { region: { id: number } }[]; change: unknown })
  .map((a) => ({ ids: a.faces.map((f) => f.region.id), change: a.change }));
const section = (name: string) => screen.findByRole("region", { name });
const show = (editable = true) => render(<FacesPage editable={editable} />);

it("says yes to everyone a person might be, the surest first", async () => {
  show();
  const ada = await section(t.isThis("Ada"));
  expect(within(ada).getAllByRole("button", { name: /% sure/ }).map((b) => b.textContent)).toEqual(["97%", "61%"]);
  await userEvent.click(within(ada).getByRole("button", { name: t.yesAll(2, "Ada") }));
  await waitFor(() => expect(sent()).toEqual([{ ids: [2, 1], change: { kind: "name", name: "Ada" } }]));
  expect(useToasts.getState().toasts.at(-1)?.message).toBe(t.done(2, "Ada"));
});

it("says yes only to the faces that show", async () => {
  faces = Array.from({ length: 60 }, (_, i) => face(i + 1, { guess: { name: "Ada", percent: 90 } }));
  show();
  const ada = await section(t.isThis("Ada"));
  await userEvent.click(within(ada).getByRole("button", { name: t.yesAll(48, "Ada") }));
  await waitFor(() => expect(sent()[0]?.ids).toHaveLength(48));
  await userEvent.click(within(ada).getByRole("button", { name: t.more(12) }));
  expect(within(ada).getByRole("button", { name: t.yesAll(60, "Ada") })).toBeInTheDocument();
});

it("draws hundreds of people in portions", async () => {
  faces = Array.from({ length: 70 }, (_, i) => face(i + 1, { guess: { name: `Person ${i}`, percent: 90 } }));
  show();
  await section(t.isThis("Person 29"));
  expect(screen.queryByRole("region", { name: t.isThis("Person 30") })).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: t.moreGroups(30) }));
  await userEvent.click(screen.getByRole("button", { name: t.moreGroups(10) }));
  await section(t.isThis("Person 69"));
  expect(screen.queryByRole("button", { name: /more group/ })).toBeNull();
});

it("refuses one guess", async () => {
  show();
  const ada = await section(t.isThis("Ada"));
  await userEvent.click(within(ada).getAllByRole("button", { name: t.no("Ada") })[0]!);
  await waitFor(() => expect(sent()).toEqual([{ ids: [2], change: { kind: "not_person", name: "Ada" } }]));
});

it("names look-alikes together, and any faces that are picked", async () => {
  show();
  await userEvent.click(within(await section(t.alike)).getByRole("button", { name: t.nameThese }));
  const ask = screen.getByRole("dialog", { name: t.whoIsThis });
  await userEvent.type(within(ask).getByRole("textbox", { name: t.whoIsThis }), "Bo{Enter}");
  await waitFor(() => expect(sent()).toEqual([{ ids: [3, 4], change: { kind: "name", name: "Bo" } }]));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

  await userEvent.click(within(await section(t.others)).getByRole("button", { name: t.face("") }));
  await userEvent.click(within(await section(t.isThis("Ada"))).getByRole("button", { name: t.nameSure("Ada", 61) }));
  await userEvent.click(screen.getByRole("button", { name: t.nameSelected }));
  await userEvent.click(await screen.findByRole("button", { name: t.nameSure("Ada", 12) }));
  await waitFor(() => expect(sent()[1]).toEqual({ ids: [1, 5], change: { kind: "name", name: "Ada" } }));
  await waitFor(() => expect(screen.queryByRole("button", { name: t.clear })).toBeNull());
});

it("turns Faces off before it deletes the face data", async () => {
  fake.handle("tagging_taggers", () => ({ taggers: [{ id: "faces", method: "find_faces" }, { id: "objects", method: "describe" }] }) as never);
  fake.handle("tagging_tagger_remove", () => ({ taggers: [] }) as never);
  show();
  await userEvent.click(await screen.findByRole("button", { name: t.deleteData }));
  await userEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: t.deleteYes }));
  await waitFor(() => expect(fake.calls.some((c) => c.command === "album_faces_delete")).toBe(true));
  const did = fake.calls.filter((c) => c.command === "tagging_tagger_remove" || c.command === "album_faces_delete");
  expect(did.map((c) => [c.command, c.args])).toEqual([["tagging_tagger_remove", { id: "faces" }], ["album_faces_delete", {}]]);
});

it("changes nothing in a view-only album", async () => {
  show(false);
  const ada = await section(t.isThis("Ada"));
  expect(within(ada).queryByRole("button", { name: t.yesAll(2, "Ada") })).toBeNull();
  expect(within(ada).queryByRole("button", { name: t.yes("Ada") })).toBeNull();
  expect(within(ada).getAllByRole("button", { name: t.showPhoto })).toHaveLength(2);
  expect(screen.queryByRole("button", { name: t.deleteData })).toBeNull();
});

it("closes on Escape, Back, and a new search", async () => {
  show();
  await section(t.others);
  await userEvent.keyboard("{Escape}");
  expect(useFacesPage.getState().open).toBe(false);
  act(openFaces);
  await userEvent.click(screen.getByRole("button", { name: t.back }));
  expect(useFacesPage.getState().open).toBe(false);
  act(openFaces);
  act(() => useGridStore.setState((s) => ({ query: { ...s.query, search: "lake" } })));
  expect(useFacesPage.getState().open).toBe(false);
});

it("says what to do when there are no faces", async () => {
  faces = [];
  show();
  expect(await screen.findByText(t.none)).toBeInTheDocument();
});
