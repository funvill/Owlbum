import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { api, setApi } from "../../api";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { ModelsState } from "../../api/bindings/ModelsState";
import type { TaggerDraft } from "../../api/bindings/TaggerDraft";
import { appError, createFakeApi, type FakeApi } from "../../api/fake";
import { Dialog } from "../../controls";
import { createTaggingFake, fakeCustomModel, fakeModelsState } from "../../api/fake/tagging";
import { seriousFindings } from "../../test/axe";
import { taggingSettingsText as t } from "../../text/app";
import { useAlbumStore } from "../album/session";
import { useGridStore } from "../grid/store";
import { resetModelQueue } from "./modelQueue";
import { TaggingSettings, modelSize, modelSpeed } from "./TaggingSettings";
import { formFor, freeName, listsFor } from "./taggers";

const NO_OPTIONS = { words: null, own_words: [], threshold: null, max_labels: null, program: null, time_limit: null, look_closer: false };

function draft(name: string, method: TaggerDraft["method"], model: string): TaggerDraft {
  return { name, method, model_id: model, options: { ...NO_OPTIONS } };
}

const KEYWORDS = draft("Keywords", "match_words", "clip-base-q8");
const DESCRIPTION = draft("Description", "describe", "florence2-base-q8");

type Shown = FakeApi & {
  /** What later reads of the models see; the tagger list stays the fake's own. */
  next: (changes: Record<string, Partial<ModelInfo>>, rest?: Partial<ModelsState>) => void;
};

/**
 * Renders the tab against a fake whose tagger commands keep a real list
 * (starting with `taggers`) and whose models are the catalogue with `changes`.
 */
function show(
  changes: Record<string, Partial<ModelInfo>> = {},
  taggers: TaggerDraft[] = [],
  rest: Partial<ModelsState> = {},
): Shown {
  const tagging = createTaggingFake();
  for (const d of taggers) tagging.tagging_tagger_add({ tagger: d });
  let models: ModelsState = { ...fakeModelsState(), ...rest };
  const apply = (c: Record<string, Partial<ModelInfo>>, r: Partial<ModelsState>) => {
    const base = { ...fakeModelsState(), ...r };
    const extra = (r.models ?? []).filter((m) => !base.models.some((b) => b.id === m.id));
    models = { ...base, models: [...base.models, ...extra].map((m) => ({ ...m, ...c[m.id] })) };
  };
  apply(changes, rest);
  const fake = createFakeApi({
    ...tagging,
    tagging_models: () => ({ ...structuredClone(models), taggers: tagging.tagging_taggers({}) as ModelsState["taggers"] }),
  }) as Shown;
  fake.next = (c, r = {}) => apply(c, r);
  setApi(fake);
  render(<TaggingSettings />);
  return fake;
}

const calls = (fake: FakeApi, command: string) => fake.calls.filter((c) => c.command === command).map((c) => c.args);

/** The list of taggers, once it has been read. */
const taggerList = () => screen.findByRole("list", { name: t.jobs.yours });

/** One tagger's row, by its name. */
const row = (name: string) => within(screen.getByRole("listitem", { name: new RegExp(`^${name}( ·|$)`) }));

/** One model's row in "Models on this computer". */
const modelRow = (label: string) => {
  const list = screen.getByRole("list", { name: t.models.title });
  const item = within(list)
    .getAllByRole("listitem")
    .find((li) => li.querySelector("strong")?.textContent === label);
  if (item === undefined) throw new Error(`no model row ${label}`);
  return within(item);
};

const names = () =>
  within(screen.getByRole("list", { name: t.jobs.yours }))
    .getAllByRole("listitem")
    .map((li) => li.querySelector("strong")?.textContent);

/** The taggers as the fake keeps them. */
const listed = async () => (await api().invoke("tagging_taggers")).taggers;

async function openMenu(user: ReturnType<typeof userEvent.setup>, name: string) {
  await user.click(row(name).getByRole("button", { name: t.menu(name) }));
  return screen.getByRole("menu");
}

/** Opens Advanced: the form for any tagger, search by meaning and the models on this computer. */
async function openAdvanced(user: ReturnType<typeof userEvent.setup>) {
  const button = await screen.findByRole("button", { name: t.jobs.advanced });
  if (button.getAttribute("aria-expanded") === "false") await user.click(button);
}

beforeEach(() => {
  document.body.innerHTML = "";
  resetModelQueue();
  act(() => useAlbumStore.setState({ status: null }));
});

describe("the size and speed text", () => {
  it("writes megabytes, gigabytes and the speed as the spec says", () => {
    expect(modelSize(155_851_446)).toBe("156 MB");
    expect(modelSize(277_470_179)).toBe("277 MB");
    expect(modelSize(1_300_000_000)).toBe("1.3 GB");
    expect(modelSize(4_210_000)).toBe("4.2 MB");
    expect(modelSpeed(0.1)).toBe("less than a second a photo");
    expect(modelSpeed(6)).toBe("about 6 s a photo");
    expect(modelSpeed(19.6)).toBe("about 20 s a photo");
  });

  it("finds a free name for a template, ignoring case", () => {
    const list = [{ id: "keywords", name: "keywords", method: "match_words" as const, model_id: "clip-base-q8", options: NO_OPTIONS, paused: false }];
    expect(freeName("Keywords", list)).toBe("Keywords 2");
    expect(freeName("Objects", list)).toBe("Objects");
    expect(formFor("objects", fakeModelsState().models, list)).toMatchObject({ method: "describe", model: "florence2-base-q8" });
    expect(formFor("own", fakeModelsState().models, list)).toMatchObject({ method: "match_words", words: "own" });
  });

  it("offers every word list on every CLIP model, its own first (issue 290)", () => {
    const clip = fakeModelsState().models.find((m) => m.id === "clip-base-q8");
    expect(listsFor(clip)).toEqual(["keywords", "own", "species"]);
    expect(listsFor(clip === undefined ? undefined : { ...clip, words: "species" })).toEqual(["species", "keywords", "own"]);
    expect(listsFor(fakeModelsState().models.find((m) => m.method === "describe"))).toEqual([]);
  });
});

describe("Settings → Photo tagging: the list of taggers", () => {
  it("shows loading, then the question, with everything else under Advanced", async () => {
    const user = userEvent.setup();
    show();
    expect(screen.getByText(t.loading)).toBeInTheDocument();
    expect(await screen.findByRole("heading", { name: t.jobs.title })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: t.add.open })).toBeNull();
    await openAdvanced(user);
    expect(screen.getByRole("button", { name: t.add.open })).toBeInTheDocument();
    expect(screen.getByText(t.meaning.none)).toBeInTheDocument();
  });

  it("shows a failure to load in place of the section", async () => {
    setApi(
      createFakeApi({
        tagging_models: () => {
          throw appError("internal", "Couldn't read the settings.");
        },
      }),
    );
    render(<TaggingSettings />);
    expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't read the settings.");
  });

  it("shows each tagger with its model, size, speed and licence, in order", async () => {
    show({}, [DESCRIPTION, KEYWORDS]);
    await taggerList();
    expect(names()).toEqual(["Description", "Keywords"]);
    expect(row("Description").getByText("Florence-2 base")).toBeInTheDocument();
    expect(row("Description").getByText("277 MB").parentElement).toHaveTextContent("277 MB · about 6 s a photo · MIT licence (opens in your browser)");
    expect(row("Keywords").getByText("CLIP base")).toBeInTheDocument();
    expect(row("Keywords").getByText(t.waiting)).toBeInTheDocument();
    expect(await seriousFindings(document.body)).toEqual([]);
  });

  it("puts the model's install state at the right of each row", async () => {
    show(
      { "florence2-base-q8": { state: "partial" }, "clip-base-q8": { state: "ok" }, "clip-large-q8": { state: "damaged" } },
      [DESCRIPTION, KEYWORDS, draft("Large", "match_words", "clip-large-q8"), draft("Big", "describe", "florence2-large-q8")],
    );
    await taggerList();
    expect(row("Description").getByRole("button", { name: t.continueDownload })).toBeInTheDocument();
    expect(row("Keywords").queryByRole("button", { name: t.downloadAgain })).toBeNull();
    expect(row("Keywords").queryByRole("button", { name: t.remove })).toBeNull();
    expect(row("Large").getByRole("button", { name: t.downloadAgain })).toBeInTheDocument();
    expect(row("Big").getByRole("button", { name: t.download })).toBeInTheDocument();
  });

  it("marks a tagger that is not working and offers Download again", async () => {
    show({ "clip-base-q8": { state: "ok" } }, [KEYWORDS], { not_working: ["keywords"] });
    await taggerList();
    expect(row("Keywords").getByText(/^· Not working$/)).toBeInTheDocument();
    expect(row("Keywords").getByRole("button", { name: t.downloadAgain })).toBeInTheDocument();
  });

  it("says when a tagger's model is not on this computer", async () => {
    show({}, [KEYWORDS], { models: fakeModelsState().models.filter((m) => m.id !== "clip-base-q8") });
    await taggerList();
    expect(row("Keywords").getByText(t.modelGone)).toBeInTheDocument();
  });

  it("asks before downloading, follows download_progress, and reads the models again when it ends", async () => {
    const user = userEvent.setup();
    const fake = show({}, [DESCRIPTION, KEYWORDS]);
    await taggerList();
    await user.click(row("Description").getByRole("button", { name: t.download }));
    const strip = screen.getByRole("group", { name: t.confirm("Florence-2 base", "277 MB") });
    await waitFor(() => expect(within(strip).getByRole("button", { name: t.download })).toHaveFocus());
    await user.click(within(strip).getByRole("button", { name: t.cancel }));
    expect(calls(fake, "tagging_download")).toEqual([]);
    await user.click(row("Description").getByRole("button", { name: t.download }));
    await user.click(within(screen.getByRole("group", { name: /^Download Florence-2 base/ })).getByRole("button", { name: t.download }));
    expect(calls(fake, "tagging_download")).toEqual([{ model: "florence2-base-q8" }]);

    act(() => fake.emit("download_progress", { model: "clip-base-q8", received: 41, total: 100, error: null, finished: false }));
    expect(row("Keywords").getByRole("progressbar")).toHaveAttribute("aria-valuenow", "41");
    expect(row("Keywords").getByText("41%")).toBeInTheDocument();
    expect(row("Description").getByRole("button", { name: t.download })).toHaveAttribute("aria-disabled", "true");
    await user.click(row("Keywords").getByRole("button", { name: t.cancel }));
    expect(calls(fake, "tagging_download_cancel")).toHaveLength(1);

    const before = calls(fake, "tagging_models").length;
    fake.next({ "clip-base-q8": { state: "ok" } });
    act(() => fake.emit("download_progress", { model: "clip-base-q8", received: 100, total: 100, error: null, finished: true }));
    await waitFor(() => expect(calls(fake, "tagging_models").length).toBe(before + 1));
    await waitFor(() => expect(row("Keywords").queryByText(t.waiting)).toBeNull());
  });

  it("shows the last download error", async () => {
    show({}, [], { error: "Couldn't download CLIP large: The download stalled. Try again." });
    expect(await screen.findByRole("alert")).toHaveTextContent("The download stalled");
  });

  it("pauses and resumes a tagger with its switch", async () => {
    const user = userEvent.setup();
    const fake = show({}, [KEYWORDS]);
    await taggerList();
    const pause = row("Keywords").getByRole("switch", { name: t.pauseLabel("Keywords") });
    expect(pause).not.toBeChecked();
    await user.click(pause);
    expect(calls(fake, "tagging_tagger_pause")).toEqual([{ id: "keywords", paused: true }]);
    await waitFor(() => expect(row("Keywords").getByRole("switch")).toBeChecked());
    expect(row("Keywords").getByText(/Paused/)).toBeInTheDocument();
    await user.click(row("Keywords").getByRole("switch"));
    expect(calls(fake, "tagging_tagger_pause")).toEqual([
      { id: "keywords", paused: true },
      { id: "keywords", paused: false },
    ]);
  });

  it("moves a tagger up and down from its menu, with the ends disabled", async () => {
    const user = userEvent.setup();
    const fake = show({}, [DESCRIPTION, KEYWORDS]);
    await taggerList();
    const menu = await openMenu(user, "Description");
    expect(within(menu).getByRole("menuitem", { name: t.moveUp })).toHaveAttribute("aria-disabled", "true");
    expect(await seriousFindings(document.body)).toEqual([]);
    await user.click(within(menu).getByRole("menuitem", { name: t.moveDown }));
    expect(calls(fake, "tagging_tagger_move")).toEqual([{ id: "describe", to: 1 }]);
    await waitFor(() => expect(names()).toEqual(["Keywords", "Description"]));
    const again = await openMenu(user, "Description");
    expect(within(again).getByRole("menuitem", { name: t.moveDown })).toHaveAttribute("aria-disabled", "true");
    await user.click(within(again).getByRole("menuitem", { name: t.moveUp }));
    await waitFor(() => expect(names()).toEqual(["Description", "Keywords"]));
  });

  it("renames a tagger, showing a refused name under the field", async () => {
    const user = userEvent.setup();
    const fake = show({}, [DESCRIPTION, KEYWORDS]);
    await taggerList();
    await user.click(within(await openMenu(user, "Keywords")).getByRole("menuitem", { name: t.rename }));
    const field = screen.getByRole("textbox", { name: t.renameLabel("Keywords") });
    await waitFor(() => expect(field).toHaveFocus());
    await user.clear(field);
    await user.type(field, "Tag{Enter}");
    expect(await screen.findByText("Tag is a search word; choose another name for the tagger.", { selector: "span" })).toBeInTheDocument();
    expect(field).toHaveAttribute("aria-invalid", "true");
    await user.clear(field);
    await user.type(field, "description{Enter}");
    expect(await screen.findByText("There is already a tagger called description.", { selector: "span" })).toBeInTheDocument();
    await user.clear(field);
    await user.type(field, "Words{Enter}");
    await waitFor(() => expect(names()).toEqual(["Description", "Words"]));
    await waitFor(() => expect(row("Words").getByRole("button", { name: t.menu("Words") })).toHaveFocus());
    expect(calls(fake, "tagging_tagger_update").at(-1)).toEqual({ id: "keywords", tagger: { ...KEYWORDS, name: "Words" } });
  });

  it("Esc leaves renaming without saving", async () => {
    const user = userEvent.setup();
    const fake = show({}, [KEYWORDS]);
    await taggerList();
    await user.click(within(await openMenu(user, "Keywords")).getByRole("menuitem", { name: t.rename }));
    const field = screen.getByRole("textbox", { name: t.renameLabel("Keywords") });
    await user.type(field, "x{Escape}");
    expect(screen.queryByRole("textbox", { name: t.renameLabel("Keywords") })).toBeNull();
    await waitFor(() => expect(row("Keywords").getByRole("button", { name: t.menu("Keywords") })).toHaveFocus());
    expect(calls(fake, "tagging_tagger_update")).toEqual([]);
  });

  it("Esc in the rename field does not close the Settings dialog", async () => {
    const user = userEvent.setup();
    const tagging = createTaggingFake();
    tagging.tagging_tagger_add({ tagger: KEYWORDS });
    setApi(createFakeApi({ ...tagging, tagging_models: () => ({ ...fakeModelsState(), taggers: tagging.tagging_taggers({}) as ModelsState["taggers"] }) }));
    const close = vi.fn();
    render(
      <Dialog open title="Settings" onClose={close}>
        <TaggingSettings />
      </Dialog>,
    );
    await taggerList();
    await user.click(within(await openMenu(user, "Keywords")).getByRole("menuitem", { name: t.rename }));
    await user.type(screen.getByRole("textbox", { name: t.renameLabel("Keywords") }), "{Escape}");
    expect(screen.queryByRole("textbox", { name: t.renameLabel("Keywords") })).toBeNull();
    expect(close).not.toHaveBeenCalled();
  });

  it("asks before removing a tagger, with Cancel focused, then gives the list the focus", async () => {
    const user = userEvent.setup();
    const fake = show({}, [DESCRIPTION, KEYWORDS]);
    await taggerList();
    await user.click(within(await openMenu(user, "Keywords")).getByRole("menuitem", { name: t.removeTagger }));
    const strip = screen.getByRole("group", { name: t.confirmRemoveTagger("Keywords") });
    await waitFor(() => expect(within(strip).getByRole("button", { name: t.cancel })).toHaveFocus());
    await user.click(within(strip).getByRole("button", { name: t.cancel }));
    expect(calls(fake, "tagging_tagger_remove")).toEqual([]);
    await waitFor(() => expect(row("Keywords").getByRole("button", { name: t.menu("Keywords") })).toHaveFocus());
    await user.click(within(await openMenu(user, "Keywords")).getByRole("menuitem", { name: t.removeTagger }));
    await user.click(
      within(screen.getByRole("group", { name: t.confirmRemoveTagger("Keywords") })).getByRole("button", { name: t.removeTagger }),
    );
    expect(calls(fake, "tagging_tagger_remove")).toEqual([{ id: "keywords" }]);
    await waitFor(() => expect(names()).toEqual(["Description"]));
    await waitFor(() => expect(screen.getByRole("heading", { name: t.jobs.yours })).toHaveFocus());
  });

  it("chooses which tagger search by meaning uses", async () => {
    const user = userEvent.setup();
    const fake = show({ "clip-base-q8": { state: "ok" }, "clip-large-q8": { state: "ok" } }, [
      DESCRIPTION,
      KEYWORDS,
      draft("Big words", "match_words", "clip-large-q8"),
    ]);
    await taggerList();
    await openAdvanced(user);
    const select = screen.getByRole("combobox", { name: t.meaning.label });
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual([
      t.meaning.firstNamed("Keywords"),
      "Keywords",
      "Big words",
    ]);
    await user.selectOptions(select, "Big words");
    expect(calls(fake, "tagging_tagger_meaning")).toEqual([{ id: "t-000000000001" }]);
    await waitFor(() => expect(select).toHaveValue("t-000000000001"));
    await user.selectOptions(select, t.meaning.first);
    expect(calls(fake, "tagging_tagger_meaning").at(-1)).toEqual({ id: null });
  });

  it("lists the models on this computer with their taggers, and asks before removing one", async () => {
    const user = userEvent.setup();
    const fake = show({ "clip-base-q8": { state: "ok" }, "florence2-large-q8": { state: "ok" } }, [KEYWORDS]);
    await taggerList();
    await openAdvanced(user);
    expect(modelRow("CLIP base").getByText(/Used by Keywords/)).toBeInTheDocument();
    expect(modelRow("Florence-2 large").getByText(new RegExp(t.models.unused))).toBeInTheDocument();
    const remove = modelRow("CLIP base").getByRole("button", { name: t.models.removeLabel("CLIP base") });
    await user.click(remove);
    const asked = screen.getByRole("group", { name: t.models.confirm("CLIP base", "Keywords") });
    await user.click(within(asked).getByRole("button", { name: t.cancel }));
    await waitFor(() => expect(modelRow("CLIP base").getByRole("button", { name: t.models.removeLabel("CLIP base") })).toHaveFocus());
    expect(calls(fake, "tagging_remove")).toEqual([]);
    await user.click(modelRow("CLIP base").getByRole("button", { name: t.models.removeLabel("CLIP base") }));
    const strip = screen.getByRole("group", { name: t.models.confirm("CLIP base", "Keywords") });
    await waitFor(() => expect(within(strip).getByRole("button", { name: t.cancel })).toHaveFocus());
    await user.click(within(strip).getByRole("button", { name: t.remove }));
    expect(calls(fake, "tagging_remove")).toEqual([{ model: "clip-base-q8" }]);
    await waitFor(() => expect(screen.queryByRole("list", { name: t.jobs.yours })).toBeNull());
  });
});

describe("Settings → Photo tagging: Add tagger…", () => {
  const w = t.add;

  async function start(user: ReturnType<typeof userEvent.setup>, template: string) {
    await openAdvanced(user);
    await user.click(await screen.findByRole("button", { name: w.open }));
    await user.click(screen.getByRole("radio", { name: template }));
    await user.click(screen.getByRole("button", { name: w.next }));
  }

  it("offers the eight templates, then fills in the Keywords tagger and adds it", async () => {
    const user = userEvent.setup();
    const fake = show();
    await openAdvanced(user);
    await user.click(await screen.findByRole("button", { name: w.open }));
    const templates = screen.getByRole("radiogroup", { name: w.templates });
    expect(within(templates).getAllByRole("radio").map((r) => r.closest("label")?.querySelector(".ow-check__label")?.textContent)).toEqual([
      "Description",
      "Objects",
      "Keywords",
      "Species",
      "Birds",
      "Your own words",
      "Local program",
      "Blank",
    ]);
    expect(within(templates).getByRole("radio", { name: "Description" })).toHaveFocus();
    expect(await seriousFindings(document.body)).toEqual([]);
    await user.click(within(templates).getByRole("radio", { name: "Keywords" }));
    await user.click(screen.getByRole("button", { name: w.next }));

    expect(screen.getByRole("textbox", { name: w.name })).toHaveValue("Keywords");
    expect(screen.getByRole("textbox", { name: w.name })).toHaveFocus();
    expect(screen.getByRole("combobox", { name: w.method })).toHaveValue("match_words");
    expect(screen.getByRole("combobox", { name: w.model })).toHaveValue("clip-base-q8");
    expect(screen.getByRole("combobox", { name: w.words })).toHaveValue("keywords");
    expect(await seriousFindings(document.body)).toEqual([]);
    await user.click(screen.getByRole("button", { name: w.submit }));
    expect(calls(fake, "tagging_tagger_add")).toEqual([{ tagger: { ...KEYWORDS, options: { ...NO_OPTIONS, words: "keywords" } } }]);
    await waitFor(() => expect(names()).toEqual(["Keywords"]));
    await waitFor(() => expect(screen.getByRole("button", { name: w.open })).toHaveFocus());
  });

  it("adds a Birds tagger with a model from this computer, looking closer (issue 310)", async () => {
    const user = userEvent.setup();
    const fake = show();
    await start(user, "Birds");
    expect(screen.getByRole("combobox", { name: w.method })).toHaveValue("classify");
    expect(screen.getByRole("combobox", { name: w.model })).toHaveValue("");
    expect(screen.getByText(w.birdsNote)).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: w.lookCloser })).toBeChecked();
    expect(screen.getByRole("spinbutton", { name: w.maxLabels })).toHaveValue(3);
    await user.click(screen.getByRole("button", { name: w.openManual }));
    expect(calls(fake, "app_open_manual")).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: w.addFolder }));
    await waitFor(() => expect(screen.getByRole("combobox", { name: w.model })).toHaveValue("local-owlbum-birds-model-0f3a9c21"));
    expect(await seriousFindings(document.body)).toEqual([]);
    await user.click(screen.getByRole("button", { name: w.submit }));
    expect(calls(fake, "tagging_tagger_add")).toEqual([
      {
        tagger: {
          name: "Birds",
          method: "classify",
          model_id: "local-owlbum-birds-model-0f3a9c21",
          options: { ...NO_OPTIONS, max_labels: 3, look_closer: true },
        },
      },
    ]);
  });

  it("names a copy Keywords 2, and refuses an empty or reserved name under the field", async () => {
    const user = userEvent.setup();
    const fake = show({}, [KEYWORDS]);
    await start(user, "Keywords");
    const name = screen.getByRole("textbox", { name: w.name });
    expect(name).toHaveValue("Keywords 2");
    await user.clear(name);
    await user.click(screen.getByRole("button", { name: w.submit }));
    expect(name).toHaveAccessibleDescription(w.needsName);
    await waitFor(() => expect(name).toHaveFocus());
    expect(calls(fake, "tagging_tagger_add")).toEqual([]);
    await user.type(name, "Object");
    await user.click(screen.getByRole("button", { name: w.submit }));
    await waitFor(() => expect(name).toHaveAccessibleDescription("Object is a search word; choose another name for the tagger."));
    expect(names()).toEqual(["Keywords"]);
  });

  it("adds a tagger for your own words, with a threshold and the most labels", async () => {
    const user = userEvent.setup();
    const fake = show();
    await start(user, "Your own words");
    expect(screen.getByRole("combobox", { name: w.words })).toHaveValue("own");
    await user.type(screen.getByRole("textbox", { name: w.ownWords }), "receipt, whiteboard{Enter}screenshot");
    const threshold = screen.getByRole("spinbutton", { name: w.threshold });
    await user.type(threshold, "2");
    await user.click(screen.getByRole("button", { name: w.submit }));
    expect(threshold).toHaveAccessibleDescription(w.badThreshold);
    await user.clear(threshold);
    await user.type(threshold, "0.3");
    await user.type(screen.getByRole("spinbutton", { name: w.maxLabels }), "4");
    await user.click(screen.getByRole("button", { name: w.submit }));
    expect(calls(fake, "tagging_tagger_add")).toEqual([
      {
        tagger: {
          name: "Your own words",
          method: "match_words",
          model_id: "clip-base-q8",
          options: { ...NO_OPTIONS, words: "own", own_words: ["receipt", "whiteboard", "screenshot"], threshold: 0.3, max_labels: 4 },
        },
      },
    ]);
    await waitFor(() => expect(names()).toEqual(["Your own words"]));
  });

  it("Objects is a Describe tagger with no options; Back returns to the templates and Cancel closes", async () => {
    const user = userEvent.setup();
    const fake = show();
    await start(user, "Objects");
    expect(screen.getByRole("combobox", { name: w.method })).toHaveValue("describe");
    expect(screen.queryByRole("spinbutton")).toBeNull();
    expect(screen.queryByRole("button", { name: w.findModel })).toBeNull();
    await user.click(screen.getByRole("button", { name: w.back }));
    expect(screen.getByRole("radiogroup", { name: w.templates })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: w.cancel }));
    expect(screen.queryByRole("radiogroup", { name: w.templates })).toBeNull();
    expect(calls(fake, "tagging_tagger_add")).toEqual([]);
  });

  it("Blank asks for a name and a model", async () => {
    const user = userEvent.setup();
    show();
    await start(user, "Blank");
    await user.click(screen.getByRole("button", { name: w.submit }));
    expect(screen.getByRole("textbox", { name: w.name })).toHaveAccessibleDescription(w.needsName);
    expect(screen.getByRole("combobox", { name: w.model })).toHaveAccessibleDescription(w.needsModel);
    await user.selectOptions(screen.getByRole("combobox", { name: w.method }), "Match words");
    expect(screen.getByRole("combobox", { name: w.model })).toHaveValue("clip-base-q8");
  });
});

describe("Settings → Photo tagging: Edit… (issue 294)", () => {
  const w = t.add;
  const OWN: TaggerDraft = {
    name: "Paperwork",
    method: "match_words",
    model_id: "clip-base-q8",
    options: { ...NO_OPTIONS, words: "own", own_words: ["receipt", "whiteboard"], threshold: 0.3, max_labels: 4 },
  };

  it("opens the tagger's own values, saves new options through tagging_tagger_update, and keeps its id", async () => {
    const user = userEvent.setup();
    const fake = show({}, [DESCRIPTION, OWN]);
    await taggerList();
    await user.click(within(await openMenu(user, "Paperwork")).getByRole("menuitem", { name: t.edit }));
    const panel = screen.getByRole("region", { name: t.editTitle("Paperwork") });
    const name = within(panel).getByRole("textbox", { name: w.name });
    expect(name).toHaveValue("Paperwork");
    await waitFor(() => expect(name).toHaveFocus());
    expect(within(panel).getByRole("combobox", { name: w.method })).toHaveValue("match_words");
    expect(within(panel).getByRole("combobox", { name: w.model })).toHaveValue("clip-base-q8");
    expect(within(panel).getByRole("combobox", { name: w.words })).toHaveValue("own");
    expect(within(panel).getByRole("textbox", { name: w.ownWords })).toHaveValue("receipt, whiteboard");
    expect(within(panel).getByRole("spinbutton", { name: w.threshold })).toHaveValue(0.3);
    expect(within(panel).getByRole("spinbutton", { name: w.maxLabels })).toHaveValue(4);
    expect(within(panel).queryByRole("button", { name: w.back })).toBeNull();
    expect(await seriousFindings(document.body)).toEqual([]);

    await user.clear(name);
    await user.type(name, "description");
    await user.click(within(panel).getByRole("button", { name: t.save }));
    expect(name).toHaveAccessibleDescription(w.nameTaken("description"));
    expect(calls(fake, "tagging_tagger_update")).toEqual([]);

    await user.clear(name);
    await user.type(name, "Paperwork");
    await user.type(within(panel).getByRole("textbox", { name: w.ownWords }), ", screenshot");
    await user.clear(within(panel).getByRole("spinbutton", { name: w.threshold }));
    await user.type(within(panel).getByRole("spinbutton", { name: w.maxLabels }), "0");
    await user.click(within(panel).getByRole("button", { name: t.save }));
    const id = (await listed()).find((x) => x.name === "Paperwork")?.id;
    expect(calls(fake, "tagging_tagger_update")).toEqual([
      {
        id,
        tagger: {
          ...OWN,
          options: { ...OWN.options, own_words: ["receipt", "whiteboard", "screenshot"], threshold: null, max_labels: 40 },
        },
      },
    ]);
    await waitFor(() => expect(screen.queryByRole("region", { name: t.editTitle("Paperwork") })).toBeNull());
    expect(names()).toEqual(["Description", "Paperwork"]);
    expect((await listed()).map((x) => x.id)).toEqual(["describe", id]);
    await waitFor(() => expect(row("Paperwork").getByRole("button", { name: t.menu("Paperwork") })).toHaveFocus());
  });

  it("Cancel closes without saving; a Local program opens with its command and arguments", async () => {
    const user = userEvent.setup();
    const program: TaggerDraft = {
      name: "Ollama",
      method: "local_program",
      model_id: null,
      options: { ...NO_OPTIONS, program: { form: "command", program: "tag.exe", args: ["{path}", "--fast"] }, time_limit: 30, look_closer: false },
    };
    const fake = show({}, [program]);
    await taggerList();
    await user.click(within(await openMenu(user, "Ollama")).getByRole("menuitem", { name: t.edit }));
    const panel = screen.getByRole("region", { name: t.editTitle("Ollama") });
    expect(within(panel).getByRole("combobox", { name: w.method })).toHaveValue("local_program");
    expect(within(panel).getByRole("textbox", { name: t.program.command })).toHaveValue("tag.exe");
    expect(within(panel).getByRole("textbox", { name: t.program.args })).toHaveValue("{path}\n--fast");
    expect(within(panel).getByRole("spinbutton", { name: t.program.timeLimit })).toHaveValue(30);
    await user.click(within(panel).getByRole("button", { name: w.cancel }));
    expect(screen.queryByRole("region", { name: t.editTitle("Ollama") })).toBeNull();
    await waitFor(() => expect(row("Ollama").getByRole("button", { name: t.menu("Ollama") })).toHaveFocus());
    expect(calls(fake, "tagging_tagger_update")).toEqual([]);
    // Saving unchanged sends the same draft back.
    await user.click(within(await openMenu(user, "Ollama")).getByRole("menuitem", { name: t.edit }));
    await user.click(within(screen.getByRole("region", { name: t.editTitle("Ollama") })).getByRole("button", { name: t.save }));
    await waitFor(() => expect(calls(fake, "tagging_tagger_update")).toHaveLength(1));
    expect(calls(fake, "tagging_tagger_update")[0]).toMatchObject({ tagger: program });
  });
});

describe("Settings → Photo tagging: Species from Hugging Face (issue 239)", () => {
  const BIRD = "chriamue/bird-species-classifier";
  const w = t.search;

  async function species(user: ReturnType<typeof userEvent.setup>) {
    await openAdvanced(user);
    await user.click(await screen.findByRole("button", { name: t.add.open }));
    await user.click(screen.getByRole("radio", { name: "Species" }));
    await user.click(screen.getByRole("button", { name: t.add.next }));
  }

  const search = async (user: ReturnType<typeof userEvent.setup>, query: string) => {
    await user.type(screen.getByRole("searchbox", { name: w.label }), query);
    await user.click(screen.getByRole("button", { name: w.button }));
  };

  it("opens the search, adds and downloads a model, and makes it the Species tagger's", async () => {
    const user = userEvent.setup();
    const fake = show();
    await species(user);
    expect(screen.getByRole("combobox", { name: t.add.method })).toHaveValue("classify");
    await search(user, " bird ");
    expect(calls(fake, "tagging_hf_search")).toEqual([{ query: "bird" }]);
    const list = await screen.findByRole("list", { name: w.results });
    const items = within(list).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent(`${BIRD}216,360 downloads · mit · 34 MB`);
    expect(items[2]).toHaveTextContent(w.notUsable("it has no ONNX file"));
    expect(await seriousFindings(document.body)).toEqual([]);

    const custom = fakeCustomModel(BIRD);
    fake.next({}, { models: [...fakeModelsState().models, custom] });
    await user.click(within(list).getByRole("button", { name: w.addLabel(BIRD) }));
    const strip = screen.getByRole("group", { name: w.confirm(BIRD, "34 MB", "mit") });
    await waitFor(() => expect(within(strip).getByRole("button", { name: w.confirmAdd })).toHaveFocus());
    await user.click(within(strip).getByRole("button", { name: w.confirmAdd }));
    await waitFor(() => expect(calls(fake, "tagging_custom_add")).toEqual([{ repo: BIRD, revision: "c8b211833491b1032250462c2b7e53e02f4de336" }]));
    await waitFor(() => expect(calls(fake, "tagging_download")).toEqual([{ model: custom.id }]));
    expect(await within(list).findByText(w.added)).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("combobox", { name: t.add.model })).toHaveValue(custom.id));
    // Its download shows, and can be cancelled, before any tagger uses it.
    act(() => fake.emit("download_progress", { model: custom.id, received: 10, total: 100, error: null, finished: false }));
    expect(modelRow(BIRD).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "10");
    expect(modelRow(BIRD).getByRole("button", { name: t.cancel })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.add.submit }));
    expect(calls(fake, "tagging_tagger_add")).toEqual([{ tagger: draft("Species", "classify", custom.id) }]);
    await waitFor(() => expect(names()).toEqual(["Species"]));
  });

  it("asks for 2 letters, shows a failed search and says when nothing matches", async () => {
    const user = userEvent.setup();
    const fake = show();
    await species(user);
    await search(user, "b");
    expect(await screen.findByRole("alert")).toHaveTextContent(w.tooShort);
    expect(calls(fake, "tagging_hf_search")).toEqual([]);
    fake.handle("tagging_hf_search", () => {
      throw appError("hf_search_failed", "Couldn't reach Hugging Face. Check the internet connection and try again.");
    });
    await search(user, "ird");
    expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't reach Hugging Face");
    fake.handle("tagging_hf_search", () => ({ models: [] }));
    await user.clear(screen.getByRole("searchbox", { name: w.label }));
    await search(user, "zebra finch");
    expect(await screen.findByText(w.none("zebra finch"))).toBeInTheDocument();
  });

  it("shows why Add refused a model, and downloads nothing", async () => {
    const user = userEvent.setup();
    const fake = show();
    fake.handle("tagging_custom_add", () => {
      throw appError("model_not_usable", `${BIRD} can't be used: its labels are numbers, not names`);
    });
    await species(user);
    await search(user, "bird");
    await user.click(await screen.findByRole("button", { name: w.addLabel(BIRD) }));
    await user.click(screen.getByRole("button", { name: w.confirmAdd }));
    expect(await screen.findByRole("alert")).toHaveTextContent("its labels are numbers, not names");
    expect(calls(fake, "tagging_download")).toEqual([]);
    expect(screen.getByRole("button", { name: w.addLabel(BIRD) })).toBeInTheDocument();
  });
});

describe("Settings → Photo tagging: Local program (issue 286)", () => {
  const w = t.add;
  const p = t.program;

  async function start(user: ReturnType<typeof userEvent.setup>) {
    await openAdvanced(user);
    await user.click(await screen.findByRole("button", { name: w.open }));
    await user.click(screen.getByRole("radio", { name: "Local program" }));
    await user.click(screen.getByRole("button", { name: w.next }));
  }

  const photo = { id: 7, index: 0 } as unknown as NonNullable<ReturnType<typeof useGridStore.getState>["current"]>;

  beforeEach(() => {
    act(() => useGridStore.setState({ current: null }));
  });

  it("adds a command with its arguments one per line and a time limit, with no model", async () => {
    const user = userEvent.setup();
    const fake = show();
    await start(user);
    expect(screen.getByRole("combobox", { name: w.method })).toHaveValue("local_program");
    expect(screen.queryByRole("combobox", { name: w.model })).toBeNull();
    expect(screen.queryByRole("button", { name: w.findModel })).toBeNull();
    expect(screen.getByRole("textbox", { name: p.args })).toHaveValue("{path}");
    await user.click(screen.getByRole("button", { name: w.submit }));
    expect(screen.getByRole("textbox", { name: p.command })).toHaveAccessibleDescription(p.needsCommand);
    expect(calls(fake, "tagging_tagger_add")).toEqual([]);
    await user.type(screen.getByRole("textbox", { name: p.command }), "C:\\Tools\\tag.exe");
    await user.type(screen.getByRole("textbox", { name: p.args }), "{Enter}--fast{Enter}{Enter}");
    const limit = screen.getByRole("spinbutton", { name: p.timeLimit });
    await user.type(limit, "0");
    await user.click(screen.getByRole("button", { name: w.submit }));
    expect(limit).toHaveAccessibleDescription(p.badTimeLimit);
    await user.clear(limit);
    await user.type(limit, "30");
    expect(await seriousFindings(document.body)).toEqual([]);
    await user.click(screen.getByRole("button", { name: w.submit }));
    expect(calls(fake, "tagging_tagger_add")).toEqual([
      {
        tagger: {
          name: "Local program",
          method: "local_program",
          model_id: null,
          options: {
            ...NO_OPTIONS,
            program: { form: "command", program: "C:\\Tools\\tag.exe", args: ["{path}", "--fast"] },
            time_limit: 30, look_closer: false,
          },
        },
      },
    ]);
    await waitFor(() => expect(names()).toEqual(["Local program"]));
    expect(row("Local program").getByText("Local program · C:\\Tools\\tag.exe {path} --fast")).toBeInTheDocument();
  });

  it("tests an address on this photo and shows the reply, or asks for a photo first", async () => {
    const user = userEvent.setup();
    const fake = show();
    const reply = () => within(document.querySelector<HTMLElement>(".ow-tagging-settings__add")!).getByRole("status");
    await start(user);
    await user.selectOptions(screen.getByRole("combobox", { name: p.form }), p.forms.endpoint);
    const url = screen.getByRole("textbox", { name: p.url });
    await user.click(screen.getByRole("button", { name: p.test }));
    expect(url).toHaveAccessibleDescription(p.needsUrl);
    expect(calls(fake, "tagging_program_test")).toEqual([]);
    await user.type(url, "localhost:11434/api/generate");
    await user.click(screen.getByRole("button", { name: p.test }));
    expect(reply()).toHaveTextContent(p.noPhoto);
    act(() => useGridStore.setState({ current: photo }));
    await user.click(screen.getByRole("button", { name: p.test }));
    await waitFor(() => expect(reply()).toHaveTextContent("A fake photo."));
    expect(reply()).toHaveTextContent("fake, test (0.50)");
    expect(calls(fake, "tagging_program_test")).toEqual([
      {
        id: 7,
        tagger: {
          name: "Local program",
          method: "local_program",
          model_id: null,
          options: {
            ...NO_OPTIONS,
            program: { form: "endpoint", url: "localhost:11434/api/generate", body: null },
            time_limit: null, look_closer: false,
          },
        },
      },
    ]);
    expect(calls(fake, "tagging_tagger_add")).toEqual([]);
  });

  it("shows why a test failed, and tests a saved tagger from its row", async () => {
    const user = userEvent.setup();
    const saved: TaggerDraft = {
      name: "Mine",
      method: "local_program",
      model_id: null,
      options: { ...NO_OPTIONS, program: { form: "command", program: "fail.exe", args: [] }, time_limit: null, look_closer: false },
    };
    const fake = show({}, [saved]);
    await taggerList();
    act(() => useGridStore.setState({ current: photo }));
    await user.click(row("Mine").getByRole("button", { name: p.testLabel("Mine") }));
    await waitFor(() =>
      expect(row("Mine").getByRole("status")).toHaveTextContent("The program ended with code 3: the model file is missing"),
    );
    expect(calls(fake, "tagging_program_test")).toEqual([{ id: 7, tagger: saved }]);
  });

  it("shows a refusal of the address under its field", async () => {
    const user = userEvent.setup();
    const fake = show();
    fake.handle("tagging_tagger_add", () => {
      throw appError("tagger_invalid", "example.com is not this computer.", { field: "program" });
    });
    await start(user);
    await user.selectOptions(screen.getByRole("combobox", { name: p.form }), p.forms.endpoint);
    await user.type(screen.getByRole("textbox", { name: p.url }), "http://example.com/x");
    await user.click(screen.getByRole("button", { name: w.submit }));
    await waitFor(() =>
      expect(screen.getByRole("textbox", { name: p.url })).toHaveAccessibleDescription("example.com is not this computer."),
    );
  });
});
