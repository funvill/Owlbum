// Photo info fields in the details panel (issue 311): Title, turning the
// built-in fields off, and the owner's own fields.

import { beforeEach, describe, expect, it } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../../api";
import type { Field } from "../../../api/bindings/Field";
import type { InfoPatch } from "../../../api/bindings/InfoPatch";
import type { PhotoDetail } from "../../../api/bindings/PhotoDetail";
import { createFakeApi } from "../../../api/fake";
import type { FakeApi, FakeHandlers } from "../../../api/fake";
import { fakeFields, fakeStatus } from "../../../api/fake/album";
import { defaultSettings } from "../../../api/fake/app";
import { fakeDetail } from "../../../api/fake/photo";
import { useToasts } from "../../../controls";
import { seriousFindings } from "../../../test/axe";
import { useAlbumStore } from "../../album";
import { useSettingsStore } from "../../app";
import { DetailsPanel } from "../DetailsPanel";
import { resetAlbumFields } from "../albumFields";

const initialAlbum = useAlbumStore.getState();

beforeEach(() => {
  resetAlbumFields();
  useAlbumStore.setState(initialAlbum, true);
  useSettingsStore.setState({ settings: structuredClone(defaultSettings), error: null });
  useToasts.setState({ toasts: [] });
});

const own = (id: string, name: string, kind: Field["kind"], more: Partial<Field> = {}): Field => ({
  id,
  name,
  kind,
  section: "notes",
  enabled: true,
  property: "owlbum",
  choices: [],
  builtin: false,
  used: 0,
  ...more,
});

function setup(fields: Field[], detail: Partial<PhotoDetail> = {}, more: Partial<FakeHandlers> = {}) {
  const fake = createFakeApi({
    album_fields: () => fields,
    photo_detail: ({ id }) => fakeDetail(id, detail),
    ...more,
  });
  setApi(fake);
  const view = render(<DetailsPanel current={{ id: 1 }} onNotFound={() => {}} />);
  return { fake, ...view };
}

const patches = (fake: FakeApi): InfoPatch[] =>
  fake.calls.filter((c) => c.command === "photo_set_info").map((c) => (c.args as { patch: InfoPatch }).patch);

describe("photo info fields in the details panel", () => {
  it("has a Title above Notes that saves one line of at most 200 characters", async () => {
    const user = userEvent.setup();
    const { fake } = setup(fakeFields());
    const title = await screen.findByRole("textbox", { name: "Title" });
    const notes = screen.getByRole("textbox", { name: "Notes" });
    expect(title.compareDocumentPosition(notes) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(title).toHaveAttribute("maxlength", "200");
    await user.type(title, " Great blue heron {Enter}");
    expect(patches(fake)).toEqual([{ title: "Great blue heron" }]);
    expect(await screen.findByText("Saved")).toBeInTheDocument();
  });

  it("shows a stored title and clears it with null", async () => {
    const user = userEvent.setup();
    const { fake } = setup(fakeFields(), { title: "Heron" });
    const title = await screen.findByDisplayValue("Heron");
    await user.clear(title);
    await user.tab();
    expect(patches(fake)).toEqual([{ title: null }]);
  });

  it("hides a field that is off, and says so when a section has none on", async () => {
    const fields = fakeFields().map((f) => ({ ...f, enabled: false }));
    setup(fields);
    expect(await screen.findByText(/Every field here is turned off/)).toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Notes" })).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Place name" })).toBeNull();
  });

  it("shows your own fields in the album's order, each in its section", async () => {
    const [title, notes, place] = fakeFields();
    const fields = [
      own("f-a", "Story", "long"),
      title!,
      notes!,
      place!,
      own("f-b", "Trail", "short", { section: "place" }),
      own("f-off", "Unused", "short", { enabled: false }),
    ];
    setup(fields, { fields: { "f-a": ["At dusk"], "f-b": ["Ridge loop"] } });
    const story = await screen.findByRole("textbox", { name: "Story" });
    expect(story).toHaveValue("At dusk");
    const titleBox = screen.getByRole("textbox", { name: "Title" });
    expect(story.compareDocumentPosition(titleBox) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const trail = screen.getByRole("textbox", { name: "Trail" });
    expect(trail).toHaveValue("Ridge loop");
    const placeName = screen.getByRole("textbox", { name: "Place name" });
    expect(placeName.compareDocumentPosition(trail) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(screen.queryByRole("textbox", { name: "Unused" })).toBeNull();
  });

  it("saves text of your own field as a list of one, and an emptied box as an empty list", async () => {
    const user = userEvent.setup();
    const { fake } = setup([...fakeFields(), own("f-a", "Story", "short")], { fields: { "f-a": ["old"] } });
    const box = await screen.findByRole("textbox", { name: "Story" });
    await user.clear(box);
    await user.type(box, " new {Enter}");
    await user.clear(box);
    await user.tab();
    expect(patches(fake)).toEqual([{ fields: { "f-a": ["new"] } }, { fields: { "f-a": [] } }]);
  });

  it("picks one from a list, keeps a choice that left the list, and clears with None", async () => {
    const user = userEvent.setup();
    const season = own("f-s", "Season", "one", { choices: ["spring", "autumn"] });
    const { fake } = setup([...fakeFields(), season], { fields: { "f-s": ["winter"] } });
    const list = await screen.findByRole("combobox", { name: "Season" });
    expect(list).toHaveValue("winter");
    expect(within(list).getAllByRole("option").map((o) => o.textContent)).toEqual([
      "None",
      "spring",
      "autumn",
      "winter (no longer in the list)",
    ]);
    await user.selectOptions(list, "autumn");
    await user.selectOptions(list, "");
    expect(patches(fake)).toEqual([{ fields: { "f-s": ["autumn"] } }, { fields: { "f-s": [] } }]);
  });

  it("picks several from a list with check boxes", async () => {
    const user = userEvent.setup();
    const cat = own("f-c", "Category", "many", { choices: ["birds", "sky", "bugs"] });
    const { fake, container } = setup([...fakeFields(), cat], { fields: { "f-c": ["sky"] } });
    const group = await screen.findByRole("group", { name: "Category" });
    expect(within(group).getByRole("checkbox", { name: "sky" })).toBeChecked();
    await user.click(within(group).getByRole("checkbox", { name: "birds" }));
    await user.click(within(group).getByRole("checkbox", { name: "sky" }));
    // The second tick builds on the first, before the details are read again.
    expect(patches(fake)).toEqual([{ fields: { "f-c": ["sky", "birds"] } }, { fields: { "f-c": ["birds"] } }]);
    expect(within(group).getByRole("checkbox", { name: "birds" })).toBeChecked();
    expect(within(group).getByRole("checkbox", { name: "sky" })).not.toBeChecked();
    expect(await seriousFindings(container)).toEqual([]);
  });

  it("disables your own fields in a view-only album", async () => {
    useAlbumStore.setState({ status: { ...fakeStatus("C:/a"), view_only: "chosen" } });
    const cat = own("f-c", "Category", "many", { choices: ["birds"] });
    setup([...fakeFields(), cat, own("f-a", "Story", "short")]);
    expect(await screen.findByRole("textbox", { name: "Story" })).toBeDisabled();
    expect(screen.getByRole("textbox", { name: "Title" })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "birds" })).toBeDisabled();
  });
});
