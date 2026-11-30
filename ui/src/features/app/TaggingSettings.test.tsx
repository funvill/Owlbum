import { beforeEach, describe, expect, it } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../api";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { ModelsState } from "../../api/bindings/ModelsState";
import { appError, createFakeApi, type FakeApi } from "../../api/fake";
import { fakeCustomModel, fakeModelsState, fakeTagger, fakeTaggerList } from "../../api/fake/tagging";
import { seriousFindings } from "../../test/axe";
import { taggingSettingsText as t } from "../../text/app";
import { TaggingSettings, modelSize, modelSpeed } from "./TaggingSettings";

/** The fake's models state, with some models changed. */
function stateWith(changes: Record<string, Partial<ModelInfo>>, rest: Partial<ModelsState> = {}): ModelsState {
  const s = fakeModelsState();
  s.models = s.models.map((m) => ({ ...m, ...changes[m.id] }));
  return { ...s, ...rest };
}

function show(state: ModelsState = fakeModelsState()): FakeApi {
  let current = state;
  const fake = createFakeApi({ tagging_models: () => structuredClone(current) });
  setApi(fake);
  render(<TaggingSettings />);
  // Later reads see what a test sets with `next`.
  (fake as FakeApi & { next: (s: ModelsState) => void }).next = (s) => {
    current = s;
  };
  return fake;
}

const row = (label: string) => {
  const radio = screen.getByRole("radio", { name: new RegExp(`^${label} \\(`) });
  const r = radio.closest(".ow-tagging-settings__row");
  if (!(r instanceof HTMLElement)) throw new Error("no row");
  return within(r);
};

const calls = (fake: FakeApi, command: string) => fake.calls.filter((c) => c.command === command).map((c) => c.args);

beforeEach(() => {
  document.body.innerHTML = "";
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
});

describe("Settings → Photo tagging", () => {
  it("shows loading, then both parts with Off and their models, smaller first", async () => {
    show();
    expect(screen.getByText(t.loading)).toBeInTheDocument();
    const describe = await screen.findByRole("radiogroup", { name: t.parts.describe.title });
    const radios = within(describe).getAllByRole("radio");
    expect(radios.map((r) => r.closest("label")?.textContent)).toEqual([
      "Off",
      "Florence-2 base (smaller)277 MB · about 6 s a photo · MIT",
      "Florence-2 large (larger)832 MB · about 20 s a photo · MIT",
    ]);
    expect(radios[0]).toBeChecked();
    expect(radios[1]).toBeDisabled();
    const keywords = screen.getByRole("radiogroup", { name: t.parts.keywords.title });
    expect(within(keywords).getByText("156 MB · less than a second a photo · MIT")).toBeInTheDocument();
    expect(await seriousFindings(document.body)).toEqual([]);
  });

  it("shows a failure to load in place of the section", async () => {
    const fake = createFakeApi({
      tagging_models: () => {
        throw appError("internal", "Couldn't read the settings.");
      },
    });
    setApi(fake);
    render(<TaggingSettings />);
    expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't read the settings.");
  });

  it("puts the right thing at the right of each model row", async () => {
    show(
      stateWith(
        {
          "florence2-base-q8": { state: "absent" },
          "florence2-large-q8": { state: "partial" },
          "clip-base-q8": { state: "ok" },
          "clip-large-q8": { state: "damaged" },
        },
        { taggers: fakeTaggerList([fakeTagger("keywords", "Keywords", "match_words", "clip-base-q8")]) },
      ),
    );
    await screen.findByRole("radiogroup", { name: t.parts.describe.title });
    expect(row("Florence-2 base").getByRole("button", { name: t.download })).toBeInTheDocument();
    expect(row("Florence-2 large").getByRole("button", { name: t.continueDownload })).toBeInTheDocument();
    expect(row("CLIP base").getByRole("button", { name: t.remove })).toBeInTheDocument();
    expect(row("CLIP base").queryByRole("button", { name: t.downloadAgain })).toBeNull();
    expect(row("CLIP large").getByRole("button", { name: t.downloadAgain })).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: /^CLIP base/ })).toBeChecked();
  });

  it("shows Checking… for a model being checked", async () => {
    show(stateWith({ "clip-base-q8": { state: "checking" }, "clip-large-q8": { state: "unverified" } }));
    await screen.findByRole("radiogroup", { name: t.parts.keywords.title });
    expect(row("CLIP base").getByText(t.checking)).toBeInTheDocument();
    expect(row("CLIP large").getByText(t.checking)).toBeInTheDocument();
  });

  it("offers Download again and Remove for a chosen model that is not working", async () => {
    show(
      stateWith(
        { "clip-base-q8": { state: "ok" } },
        {
          taggers: fakeTaggerList([fakeTagger("keywords", "Keywords", "match_words", "clip-base-q8")]),
          not_working: ["keywords"],
        },
      ),
    );
    await screen.findByRole("radiogroup", { name: t.parts.keywords.title });
    expect(row("CLIP base").getByRole("button", { name: t.downloadAgain })).toBeInTheDocument();
    expect(row("CLIP base").getByRole("button", { name: t.remove })).toBeInTheDocument();
  });

  it("asks before downloading, with Download focused, and then downloads", async () => {
    const user = userEvent.setup();
    const fake = show();
    await screen.findByRole("radiogroup", { name: t.parts.describe.title });
    await user.click(row("Florence-2 base").getByRole("button", { name: t.download }));
    const strip = screen.getByRole("group", { name: t.confirm("Florence-2 base", "277 MB") });
    const go = within(strip).getByRole("button", { name: t.download });
    await waitFor(() => expect(go).toHaveFocus());
    await user.click(within(strip).getByRole("button", { name: t.cancel }));
    expect(calls(fake, "tagging_download")).toEqual([]);
    await user.click(row("Florence-2 base").getByRole("button", { name: t.download }));
    await user.click(within(screen.getByRole("group", { name: /^Download Florence-2 base/ })).getByRole("button", { name: t.download }));
    expect(calls(fake, "tagging_download")).toEqual([{ model: "florence2-base-q8" }]);
  });

  it("follows download_progress, disables other downloads, and reads the models again when it ends", async () => {
    const user = userEvent.setup();
    const fake = show();
    await screen.findByRole("radiogroup", { name: t.parts.describe.title });
    act(() => fake.emit("download_progress", { model: "clip-base-q8", received: 41, total: 100, error: null, finished: false }));
    const bar = row("CLIP base").getByRole("progressbar");
    expect(bar).toHaveAttribute("aria-valuenow", "41");
    expect(row("CLIP base").getByText("41%")).toBeInTheDocument();
    const other = row("Florence-2 base").getByRole("button", { name: t.download });
    expect(other).toHaveAttribute("aria-disabled", "true");
    await user.click(row("CLIP base").getByRole("button", { name: t.cancel }));
    expect(calls(fake, "tagging_download_cancel")).toHaveLength(1);

    const before = calls(fake, "tagging_models").length;
    (fake as FakeApi & { next: (s: ModelsState) => void }).next(stateWith({ "clip-base-q8": { state: "ok" } }));
    act(() => fake.emit("download_progress", { model: "clip-base-q8", received: 100, total: 100, error: null, finished: true }));
    await waitFor(() => expect(calls(fake, "tagging_models").length).toBe(before + 1));
    expect(await row("CLIP base").findByRole("button", { name: t.remove })).toBeInTheDocument();
  });

  it("shows the last download error", async () => {
    show(fakeModelsState());
    await screen.findByRole("radiogroup", { name: t.parts.describe.title });
    document.body.innerHTML = "";
    show({ ...fakeModelsState(), error: "Couldn't download CLIP large: The download stalled. Try again." });
    expect(await screen.findByRole("alert")).toHaveTextContent("The download stalled");
  });

  it("saves a choice at once as the group's tagger, and a refused change puts the radio back", async () => {
    const user = userEvent.setup();
    const fake = show(stateWith({ "clip-base-q8": { state: "ok" }, "clip-large-q8": { state: "ok" } }));
    await screen.findByRole("radiogroup", { name: t.parts.keywords.title });
    await user.click(screen.getByRole("radio", { name: /^CLIP base/ }));
    const draft = (model: string) => ({
      name: "Keywords",
      method: "match_words",
      model_id: model,
      options: { words: null, own_words: [], threshold: null, max_labels: null },
    });
    expect(calls(fake, "tagging_tagger_add")).toEqual([{ tagger: draft("clip-base-q8") }]);
    await waitFor(() => expect(screen.getByRole("radio", { name: /^CLIP base/ })).toBeChecked());
    // Another model changes the same tagger, so its id and results stay.
    await user.click(screen.getByRole("radio", { name: /^CLIP large/ }));
    expect(calls(fake, "tagging_tagger_update")).toEqual([{ id: "keywords", tagger: draft("clip-large-q8") }]);
    await waitFor(() => expect(screen.getByRole("radio", { name: /^CLIP large/ })).toBeChecked());

    fake.handle("tagging_tagger_remove", () => {
      throw appError("no_such_tagger", "That tagger is not in the list.");
    });
    const off = within(screen.getByRole("radiogroup", { name: t.parts.keywords.title })).getByRole("radio", { name: t.off });
    await user.click(off);
    expect(await screen.findByRole("alert")).toHaveTextContent("That tagger is not in the list.");
    expect(screen.getByRole("radio", { name: /^CLIP large/ })).toBeChecked();
  });

  it("Off removes the group's tagger", async () => {
    const user = userEvent.setup();
    const fake = show(stateWith({ "clip-base-q8": { state: "ok" } }));
    await screen.findByRole("radiogroup", { name: t.parts.keywords.title });
    await user.click(screen.getByRole("radio", { name: /^CLIP base/ }));
    await waitFor(() => expect(screen.getByRole("radio", { name: /^CLIP base/ })).toBeChecked());
    const off = within(screen.getByRole("radiogroup", { name: t.parts.keywords.title })).getByRole("radio", { name: t.off });
    await user.click(off);
    expect(calls(fake, "tagging_tagger_remove")).toEqual([{ id: "keywords" }]);
    await waitFor(() => expect(off).toBeChecked());
  });

  it("removes a model", async () => {
    const user = userEvent.setup();
    const fake = show(stateWith({ "clip-base-q8": { state: "ok" } }));
    await screen.findByRole("radiogroup", { name: t.parts.keywords.title });
    await user.click(row("CLIP base").getByRole("button", { name: t.remove }));
    expect(calls(fake, "tagging_remove")).toEqual([{ model: "clip-base-q8" }]);
  });
});

describe("Settings → Photo tagging → Species (custom models, issue 239)", () => {
  const BIRD = "chriamue/bird-species-classifier";
  const w = t.search;

  const speciesRow = (repo: string) => {
    const radio = screen.getByRole("radio", { name: repo });
    const r = radio.closest(".ow-tagging-settings__row");
    if (!(r instanceof HTMLElement)) throw new Error("no row");
    return within(r);
  };

  const search = async (user: ReturnType<typeof userEvent.setup>, query: string) => {
    await user.type(screen.getByRole("searchbox", { name: w.label }), query);
    await user.click(screen.getByRole("button", { name: w.button }));
  };

  it("lists an added model under Species with its size and licence, and chooses it", async () => {
    const user = userEvent.setup();
    const custom = { ...fakeCustomModel(BIRD), state: "ok" as const };
    const fake = show({ ...fakeModelsState(), models: [...fakeModelsState().models, custom] });
    const group = await screen.findByRole("radiogroup", { name: t.parts.species.title });
    const radios = within(group).getAllByRole("radio");
    expect(radios.map((r) => r.closest("label")?.textContent)).toEqual(["Off", `${BIRD}34 MB · mit`]);
    expect(speciesRow(BIRD).getByRole("button", { name: t.remove })).toBeInTheDocument();
    await user.click(within(group).getByRole("radio", { name: BIRD }));
    expect(calls(fake, "tagging_tagger_add")).toEqual([
      {
        tagger: {
          name: "Species",
          method: "classify",
          model_id: custom.id,
          options: { words: null, own_words: [], threshold: null, max_labels: null },
        },
      },
    ]);
    await user.click(speciesRow(BIRD).getByRole("button", { name: t.remove }));
    expect(calls(fake, "tagging_remove")).toEqual([{ model: custom.id }]);
    expect(await seriousFindings(document.body)).toEqual([]);
  });

  it("searches Hugging Face and shows usable models with Add, and why the others can't be used", async () => {
    const user = userEvent.setup();
    const fake = show();
    await screen.findByRole("radiogroup", { name: t.parts.species.title });
    await search(user, " bird ");
    expect(calls(fake, "tagging_hf_search")).toEqual([{ query: "bird" }]);
    const list = await screen.findByRole("list", { name: w.results });
    const items = within(list).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    const [first, , last] = items;
    if (first === undefined || last === undefined) throw new Error("no results");
    expect(first).toHaveTextContent(`${BIRD}216,360 downloads · mit · 34 MB`);
    expect(within(first).getByRole("button", { name: w.addLabel(BIRD) })).toBeInTheDocument();
    expect(last).toHaveTextContent(w.notUsable("it has no ONNX file"));
    expect(within(last).queryByRole("button")).toBeNull();
    expect(await seriousFindings(document.body)).toEqual([]);
  });

  it("asks for 2 letters before searching, and shows a failed search", async () => {
    const user = userEvent.setup();
    const fake = show();
    await screen.findByRole("radiogroup", { name: t.parts.species.title });
    await search(user, "b");
    expect(await screen.findByRole("alert")).toHaveTextContent(w.tooShort);
    expect(calls(fake, "tagging_hf_search")).toEqual([]);
    fake.handle("tagging_hf_search", () => {
      throw appError("hf_search_failed", "Couldn't reach Hugging Face. Check the internet connection and try again.");
    });
    await search(user, "ird");
    expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't reach Hugging Face");
  });

  it("says when nothing matches", async () => {
    const user = userEvent.setup();
    const fake = show();
    fake.handle("tagging_hf_search", () => ({ models: [] }));
    await screen.findByRole("radiogroup", { name: t.parts.species.title });
    await search(user, "zebra finch");
    expect(await screen.findByText(w.none("zebra finch"))).toBeInTheDocument();
  });

  it("asks before adding, then adds, downloads and marks it added", async () => {
    const user = userEvent.setup();
    const fake = show();
    await screen.findByRole("radiogroup", { name: t.parts.species.title });
    await search(user, "bird");
    await user.click(await screen.findByRole("button", { name: w.addLabel(BIRD) }));
    const strip = screen.getByRole("group", { name: w.confirm(BIRD, "34 MB", "mit") });
    const go = within(strip).getByRole("button", { name: w.confirmAdd });
    await waitFor(() => expect(go).toHaveFocus());
    await user.click(within(strip).getByRole("button", { name: t.cancel }));
    expect(calls(fake, "tagging_custom_add")).toEqual([]);
    await user.click(screen.getByRole("button", { name: w.addLabel(BIRD) }));
    await user.click(screen.getByRole("button", { name: w.confirmAdd }));
    await waitFor(() =>
      expect(calls(fake, "tagging_custom_add")).toEqual([
        { repo: BIRD, revision: "c8b211833491b1032250462c2b7e53e02f4de336" },
      ]),
    );
    await waitFor(() => expect(calls(fake, "tagging_download")).toEqual([{ model: fakeCustomModel(BIRD).id }]));
    const list = screen.getByRole("list", { name: w.results });
    expect(await within(list).findByText(w.added)).toBeInTheDocument();
  });

  it("shows why Add refused a model, and downloads nothing", async () => {
    const user = userEvent.setup();
    const fake = show();
    fake.handle("tagging_custom_add", () => {
      throw appError("model_not_usable", `${BIRD} can't be used: its labels are numbers, not names`);
    });
    await screen.findByRole("radiogroup", { name: t.parts.species.title });
    await search(user, "bird");
    await user.click(await screen.findByRole("button", { name: w.addLabel(BIRD) }));
    await user.click(screen.getByRole("button", { name: w.confirmAdd }));
    expect(await screen.findByRole("alert")).toHaveTextContent("its labels are numbers, not names");
    expect(calls(fake, "tagging_download")).toEqual([]);
    expect(screen.getByRole("button", { name: w.addLabel(BIRD) })).toBeInTheDocument();
  });
});
