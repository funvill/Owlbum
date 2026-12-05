// Settings → Photo info (issue 311).

import { beforeEach, describe, expect, it } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../api";
import type { Field } from "../../api/bindings/Field";
import { appError, createFakeApi, type FakeApi } from "../../api/fake";
import { fakeFields, fakeStatus } from "../../api/fake/album";
import { seriousFindings } from "../../test/axe";
import { fieldsText as t } from "../../text/app";
import { useAlbumStore } from "../album";
import { FieldsSettings, choicesOf } from "./FieldsSettings";

const initialAlbum = useAlbumStore.getState();

beforeEach(() => {
  useAlbumStore.setState(initialAlbum, true);
});

const story: Field = {
  id: "f-a",
  name: "Story",
  kind: "short",
  section: "notes",
  enabled: true,
  property: "owlbum",
  choices: [],
  builtin: false,
  used: 12,
};

/** A fake that keeps the list it is sent, as the album does. */
function show(start: Field[] = fakeFields(), viewOnly = false) {
  let fields = start;
  const fake = createFakeApi({
    album_fields: () => fields,
    album_fields_set: ({ fields: next }) => {
      fields = next.map((f, i) => ({ ...f, id: f.id === "" ? `f-new${i}` : f.id }));
      return { fields, revision: 2 };
    },
  });
  setApi(fake);
  useAlbumStore.setState({ status: { ...fakeStatus("C:/a"), view_only: viewOnly ? "chosen" : null } });
  const view = render(<FieldsSettings />);
  return { fake, ...view };
}

const sent = (fake: FakeApi): Field[][] =>
  fake.calls.filter((c) => c.command === "album_fields_set").map((c) => (c.args as { fields: Field[] }).fields);

describe("Settings → Photo info", () => {
  it("asks for an album when none is open", () => {
    setApi(createFakeApi());
    render(<FieldsSettings />);
    expect(screen.getByText(t.noAlbum)).toBeInTheDocument();
  });

  it("lists Title, Notes and Place name, each with a switch, and passes the accessibility check", async () => {
    const { container } = show();
    const list = await screen.findByRole("list", { name: t.list });
    expect(within(list).getAllByRole("checkbox").map((c) => c.getAttribute("aria-label") ?? c.closest("label")?.textContent)).toHaveLength(3);
    for (const name of [t.title, t.notes, t.placeName]) {
      expect(within(list).getByRole("checkbox", { name: new RegExp(`^${name}`) })).toBeChecked();
    }
    // A built-in field cannot be changed or deleted.
    expect(screen.queryByRole("button", { name: t.remove(t.title) })).toBeNull();
    expect(screen.queryByRole("button", { name: t.change(t.title) })).toBeNull();
    expect(await seriousFindings(container)).toEqual([]);
  });

  it("turns a field off", async () => {
    const user = userEvent.setup();
    const { fake } = show();
    await user.click(await screen.findByRole("checkbox", { name: new RegExp(`^${t.title}`) }));
    expect(sent(fake)[0]?.map((f) => [f.id, f.enabled])).toEqual([
      ["title", false],
      ["notes", true],
      ["place_name", true],
    ]);
    expect(screen.getByRole("checkbox", { name: new RegExp(`^${t.title}`) })).not.toBeChecked();
  });

  it("adds a list field with its choices cleaned", async () => {
    const user = userEvent.setup();
    const { fake } = show();
    await user.click(await screen.findByRole("button", { name: t.addButton }));
    const form = screen.getByRole("form", { name: t.addTitle });
    await user.type(within(form).getByRole("textbox", { name: t.name }), "  Category ");
    await user.selectOptions(within(form).getByRole("combobox", { name: t.kind }), "many");
    await user.selectOptions(within(form).getByRole("combobox", { name: t.section }), "place");
    await user.type(within(form).getByRole("textbox", { name: t.choices }), "birds{Enter} sky {Enter}{Enter}Birds");
    await user.click(within(form).getByRole("button", { name: t.add }));
    expect(sent(fake)[0]?.at(-1)).toEqual({
      id: "",
      name: "Category",
      kind: "many",
      section: "place",
      enabled: true,
      property: "owlbum",
      choices: ["birds", "sky"],
      builtin: false,
      used: 0,
    });
    expect(await screen.findByRole("checkbox", { name: /^Category/ })).toBeChecked();
    expect(screen.queryByRole("form")).toBeNull();
  });

  it("chooses the property a field is written as", async () => {
    const user = userEvent.setup();
    const { fake } = show();
    // The built-in fields say where they are written.
    expect(await screen.findByRole("checkbox", { name: /^Title/ })).toHaveAccessibleDescription(/written as Title/);
    await user.click(screen.getByRole("button", { name: t.addButton }));
    const form = screen.getByRole("form", { name: t.addTitle });
    expect(within(form).getByRole("combobox", { name: t.property })).toHaveValue("owlbum");
    await user.type(within(form).getByRole("textbox", { name: t.name }), "Town");
    await user.selectOptions(within(form).getByRole("combobox", { name: t.property }), "city");
    await user.click(within(form).getByRole("button", { name: t.add }));
    expect(sent(fake)[0]?.at(-1)).toMatchObject({ name: "Town", property: "city" });
    expect(await screen.findByRole("checkbox", { name: /^Town/ })).toHaveAccessibleDescription(/written as City/);
  });

  it("asks for a name and for choices before it sends, and shows what the album refuses", async () => {
    const user = userEvent.setup();
    const fake = createFakeApi({
      album_fields: () => fakeFields(),
      album_fields_set: () => {
        throw appError("invalid_field", "“tag” is a word Owlbum uses. Choose another name.");
      },
    });
    setApi(fake);
    useAlbumStore.setState({ status: fakeStatus("C:/a") });
    render(<FieldsSettings />);
    await user.click(await screen.findByRole("button", { name: t.addButton }));
    const form = screen.getByRole("form", { name: t.addTitle });
    await user.click(within(form).getByRole("button", { name: t.add }));
    expect(within(form).getByRole("alert")).toHaveTextContent(t.needName);
    await user.type(within(form).getByRole("textbox", { name: t.name }), "tag");
    await user.selectOptions(within(form).getByRole("combobox", { name: t.kind }), "one");
    await user.click(within(form).getByRole("button", { name: t.add }));
    expect(within(form).getByRole("alert")).toHaveTextContent(t.needChoices);
    expect(sent(fake)).toEqual([]);
    await user.type(within(form).getByRole("textbox", { name: t.choices }), "a");
    await user.click(within(form).getByRole("button", { name: t.add }));
    expect(await within(form).findByRole("alert")).toHaveTextContent("is a word Owlbum uses");
    // The form stays open with what was typed.
    expect(within(form).getByRole("textbox", { name: t.name })).toHaveValue("tag");
  });

  it("renames one of your own fields, and its kind cannot be changed", async () => {
    const user = userEvent.setup();
    const { fake } = show([...fakeFields(), story]);
    await user.click(await screen.findByRole("button", { name: t.change("Story") }));
    const form = screen.getByRole("form", { name: t.changeTitle("Story") });
    expect(within(form).queryByRole("combobox", { name: t.kind })).toBeNull();
    const name = within(form).getByRole("textbox", { name: t.name });
    await user.clear(name);
    await user.type(name, "Backstory");
    await user.click(within(form).getByRole("button", { name: t.save }));
    expect(sent(fake)[0]?.at(-1)).toMatchObject({ id: "f-a", name: "Backstory", kind: "short" });
  });

  it("moves a field, with the ends disabled", async () => {
    const user = userEvent.setup();
    const { fake } = show();
    expect(await screen.findByRole("button", { name: t.moveUp(t.title) })).toHaveAttribute("aria-disabled", "true");
    expect(screen.getByRole("button", { name: t.moveDown(t.placeName) })).toHaveAttribute("aria-disabled", "true");
    await user.click(screen.getByRole("button", { name: t.moveDown(t.title) }));
    expect(sent(fake)[0]?.map((f) => f.id)).toEqual(["notes", "title", "place_name"]);
  });

  it("deletes one of your own fields only after saying how many photos lose a value", async () => {
    const user = userEvent.setup();
    const { fake } = show([...fakeFields(), story]);
    await user.click(await screen.findByRole("button", { name: t.remove("Story") }));
    const strip = screen.getByRole("group", { name: t.confirmRemove("Story", 12) });
    expect(strip).toHaveTextContent("12 photos have a value in it");
    expect(sent(fake)).toEqual([]);
    await user.click(within(strip).getByRole("button", { name: t.removeConfirm }));
    expect(sent(fake)[0]?.map((f) => f.id)).toEqual(["title", "notes", "place_name"]);
    expect(screen.queryByRole("checkbox", { name: /^Story/ })).toBeNull();
  });

  it("changes nothing in a view-only album", async () => {
    show([...fakeFields(), story], true);
    expect(await screen.findByRole("checkbox", { name: new RegExp(`^${t.title}`) })).toBeDisabled();
    for (const name of [t.addButton, t.remove("Story"), t.change("Story"), t.moveDown(t.title)]) {
      expect(screen.getByRole("button", { name })).toHaveAttribute("aria-disabled", "true");
    }
  });

  it("stops offering Add at 30 fields of your own", async () => {
    const many = Array.from({ length: 30 }, (_, i) => ({ ...story, id: `f-${i}`, name: `Field ${i}` }));
    show([...fakeFields(), ...many]);
    expect(await screen.findByRole("button", { name: t.addButton })).toHaveAttribute("aria-disabled", "true");
  });

  it("turns the .xmp files on, and says how many are still to write", async () => {
    const user = userEvent.setup();
    const fake = createFakeApi({
      album_fields: () => fakeFields(),
      album_sidecars: () => ({ enabled: false, waiting: 0 }),
      album_sidecars_set: ({ enabled }) => ({ enabled, waiting: 1200 }),
    });
    setApi(fake);
    useAlbumStore.setState({ status: fakeStatus("C:/a") });
    render(<FieldsSettings />);
    const box = await screen.findByRole("checkbox", { name: t.sidecars });
    expect(box).not.toBeChecked();
    expect(screen.getByText(t.sidecarsHelp)).toBeInTheDocument();
    await user.click(box);
    expect(fake.calls.find((c) => c.command === "album_sidecars_set")?.args).toEqual({ enabled: true });
    expect(await screen.findByText(t.sidecarsWaiting(1200))).toBeInTheDocument();
    expect(box).toBeChecked();
  });

  it("cannot turn the .xmp files on in a view-only album", async () => {
    show(fakeFields(), true);
    expect(await screen.findByRole("checkbox", { name: t.sidecars })).toBeDisabled();
  });
});

describe("choicesOf", () => {
  it("trims, drops blank lines and repeats that differ only in case", () => {
    expect(choicesOf(" birds \n\nsky\nBirds\n  great   blue  ")).toEqual(["birds", "sky", "great blue"]);
  });
});
