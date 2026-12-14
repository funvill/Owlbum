import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { setApi } from "../../api";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { ModelsState } from "../../api/bindings/ModelsState";
import type { TaggerDraft } from "../../api/bindings/TaggerDraft";
import { appError, createFakeApi, type FakeApi } from "../../api/fake";
import { fakeStatus } from "../../api/fake/album";
import { createTaggingFake, fakeBioclip, fakeDetector, fakeLocalModel, fakeModelsState, idleProgress } from "../../api/fake/tagging";
import { Dialog } from "../../controls";
import { seriousFindings } from "../../test/axe";
import { taggingSettingsText as t } from "../../text/app";
import { useAlbumStore } from "../album/session";
import { resetTagging, useTaggingStore } from "../album/tagging";
import { LicenceNote, licenceName, nonCommercial } from "./LicenceNote";
import { changedModel, choicesFor, hasJob, jobOf } from "./jobs";
import { resetModelQueue, useModelQueue } from "./modelQueue";
import { TaggingSettings } from "./TaggingSettings";

const w = t.jobs;
const NO_OPTIONS = { words: null, own_words: [], threshold: null, max_labels: null, program: null, time_limit: null, look_closer: false };
const BIOCLIP = "jsteinshouer/trail-bingo-bioclip-onnx";
const FOLDER = "C:\\Photos";

const draft = (name: string, method: TaggerDraft["method"], model: string, options: Partial<TaggerDraft["options"]> = {}): TaggerDraft => ({
  name,
  method,
  model_id: model,
  options: { ...NO_OPTIONS, ...options },
});

/** The tab over a fake that keeps the taggers and the models; `models` changes what the models say. */
function show({
  taggers = [],
  models = {},
  album = { photos: 2140 },
}: {
  taggers?: TaggerDraft[];
  models?: Record<string, Partial<ModelInfo>>;
  album?: Parameters<typeof fakeStatus>[1] | null;
} = {}) {
  const tagging = createTaggingFake();
  for (const d of taggers) tagging.tagging_tagger_add({ tagger: d });
  const changes = { ...models };
  const fake = createFakeApi({
    ...tagging,
    tagging_models: () => {
      const s = tagging.tagging_models({}) as ModelsState;
      return { ...s, models: s.models.map((m) => ({ ...m, ...changes[m.id] })) };
    },
  });
  setApi(fake);
  useAlbumStore.setState({ status: album === null ? null : fakeStatus(FOLDER, album) });
  render(<TaggingSettings />);
  return Object.assign(fake, {
    ready: (id: string) => {
      changes[id] = { state: "ok" };
    },
  });
}

const calls = (fake: FakeApi, command: string) => fake.calls.filter((c) => c.command === command).map((c) => c.args);
const finish = (fake: FakeApi, model: string, error: string | null = null) =>
  act(async () => fake.emit("download_progress", { model, received: 1, total: 1, error, finished: true }));

const card = (job: keyof typeof w.job) => within(screen.getByRole("listitem", { name: w.job[job].label }));
const yours = () => screen.findByRole("list", { name: w.yours });
const jobCards = () => screen.queryAllByRole("button", { name: /^Change the model for/ }).map((b) => b.getAttribute("data-change"));

beforeEach(() => {
  document.body.innerHTML = "";
  resetModelQueue();
  resetTagging();
  act(() => useAlbumStore.setState({ status: null }));
});

describe("Settings → Photo tagging: the jobs (issue 329)", () => {
  it("shows the jobs with size, estimate and licence, and no scores", async () => {
    show();
    expect(await screen.findByRole("heading", { name: w.title })).toBeInTheDocument();
    expect(jobCards()).toEqual(["tags", "objects", "descriptions", "birds", "faces"]);
    const list = screen.getByRole("list", { name: w.list });
    const facts = (job: keyof typeof w.job) => card(job).getByText(w.change).parentElement;
    expect(facts("tags")).toHaveTextContent(/^CLIP base · 156 MB · estimate: 4 min for this album's 2,140 photos · MIT licence/);
    expect(facts("descriptions")).toHaveTextContent(/^Florence-2 base · 277 MB · estimate: 3 h 34 min for this album's 2,140 photos · MIT/);
    // An added model's speed is not a measurement, so no time is promised.
    expect(facts("birds")).toHaveTextContent(new RegExp(`^BioCLIP · 303 MB · ${w.notMeasured} · MIT licence`));
    expect(facts("objects")).toHaveTextContent(new RegExp(`^D-FINE small · 42 MB · ${w.notMeasured} · Apache-2.0 licence`));
    expect(card("objects").getByText(w.models.dfine)).toBeInTheDocument();
    expect(card("birds").getByText(w.slowStart)).toBeInTheDocument();
    expect(card("birds").getByText(new RegExp(w.birdsOnly))).toBeInTheDocument();
    expect(card("birds").queryByText(w.recommended)).toBeNull();
    expect(within(list).getAllByText(w.recommended)).toHaveLength(2);
    expect(within(list).queryByRole("progressbar")).toBeNull();
    expect(within(list).queryByRole("meter")).toBeNull();
    expect(screen.getByText(w.estimateNote)).toBeInTheDocument();
    expect(await seriousFindings(document.body)).toEqual([]);
  });

  it("gives the speed a photo when no album is open, and says that tagging waits", async () => {
    const user = userEvent.setup();
    const fake = show({ album: null });
    expect(await screen.findByText(w.getNoteNoAlbum)).toBeInTheDocument();
    expect(card("descriptions").getByText("about 6 s a photo")).toBeInTheDocument();
    await user.click(card("tags").getByRole("button", { name: w.getLabel("Tags", "CLIP base") }));
    await yours();
    await waitFor(() => expect(calls(fake, "tagging_download")).toEqual([{ model: "clip-base-q8" }]));
    expect(calls(fake, "tagging_start")).toEqual([]);
    expect(screen.getByText(`Tags added. ${w.thenOpen}`)).toBeInTheDocument();
  });

  it("does not start tagging a view-only album", async () => {
    const user = userEvent.setup();
    const fake = show({ album: { photos: 10, view_only: "locked" } });
    expect(await screen.findByText(w.getNoteViewOnly)).toBeInTheDocument();
    await user.click(card("tags").getByRole("button", { name: /^Get/ }));
    await waitFor(() => expect(calls(fake, "tagging_download")).toHaveLength(1));
    expect(calls(fake, "tagging_start")).toEqual([]);
    expect(screen.getByText(`Tags added. ${w.thenViewOnly}`)).toBeInTheDocument();
  });

  it("Get adds the job, downloads its model and starts tagging, with the bar shown again", async () => {
    const user = userEvent.setup();
    const fake = show();
    act(() => useTaggingStore.setState({ dismissed: [FOLDER, "C:\\Other"] }));
    await screen.findByRole("heading", { name: w.title });
    await user.click(card("tags").getByRole("button", { name: w.getLabel("Tags", "CLIP base") }));
    const list = await yours();
    expect(within(list).getByText("Tags")).toBeInTheDocument();
    expect(calls(fake, "tagging_tagger_add")).toEqual([{ tagger: draft("Tags", "match_words", "clip-base-q8", { words: "keywords" }) }]);
    expect(calls(fake, "tagging_download")).toEqual([{ model: "clip-base-q8" }]);
    await waitFor(() => expect(calls(fake, "tagging_start")).toHaveLength(1));
    expect(useTaggingStore.getState().dismissed).toEqual(["C:\\Other"]);
    await waitFor(() => expect(screen.getByRole("heading", { name: w.yours })).toHaveFocus());
    expect(jobCards()).toEqual(["objects", "descriptions", "birds", "faces"]);
    expect(screen.getByText(`Tags added. ${w.thenDownload}`)).toBeInTheDocument();
    expect(await seriousFindings(document.body)).toEqual([]);
  });

  it("a model that is here already is only started", async () => {
    const user = userEvent.setup();
    const fake = show({ models: { "clip-base-q8": { state: "ok" } } });
    await user.click(await screen.findByRole("button", { name: w.startLabel("Tags", "CLIP base") }));
    await waitFor(() => expect(calls(fake, "tagging_start")).toHaveLength(1));
    expect(calls(fake, "tagging_download")).toEqual([]);
  });

  it("Set up recommended adds both jobs and downloads their models one after the other", async () => {
    const user = userEvent.setup();
    const fake = show();
    const box = within(await screen.findByRole("region", { name: w.setUp.title }));
    expect(box.getByText(w.setUp.note("Tags and Descriptions", "433 MB"))).toBeInTheDocument();
    expect(box.getAllByRole("button", { name: /^MIT licence/ })).toHaveLength(2);
    await user.click(box.getByRole("button", { name: w.setUp.button }));
    const list = await yours();
    expect(within(list).getAllByRole("listitem").map((li) => li.querySelector("strong")?.textContent)).toEqual(["Tags", "Descriptions"]);
    expect(screen.queryByRole("region", { name: w.setUp.title })).toBeNull();
    expect(jobCards()).toEqual(["objects", "birds", "faces"]);
    await waitFor(() => expect(calls(fake, "tagging_download")).toEqual([{ model: "clip-base-q8" }]));
    expect(within(list).getByText(w.queued)).toBeInTheDocument();
    await finish(fake, "clip-base-q8");
    await waitFor(() => expect(calls(fake, "tagging_download")).toEqual([{ model: "clip-base-q8" }, { model: "florence2-base-q8" }]));
    expect(calls(fake, "tagging_start")).toHaveLength(1);
  });

  it("goes on to the next model after a failure or a cancel, and keeps why one failed", async () => {
    const user = userEvent.setup();
    const fake = show();
    await user.click(await screen.findByRole("button", { name: w.setUp.button }));
    await waitFor(() => expect(calls(fake, "tagging_download")).toHaveLength(1));
    await finish(fake, "clip-base-q8", "Couldn't download CLIP base: no space.");
    await waitFor(() => expect(calls(fake, "tagging_download")).toHaveLength(2));
    expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't download CLIP base: no space.");
    act(() => fake.emit("download_progress", { model: "florence2-base-q8", received: 1, total: 10, error: null, finished: false }));
    await user.click(await screen.findByRole("button", { name: t.cancel }));
    await waitFor(() => expect(useModelQueue.getState()).toMatchObject({ active: null, waiting: [] }));
    expect(calls(fake, "tagging_download_cancel")).toHaveLength(1);
  });

  it("waits for a download it did not start, and a waiting one can be taken out", async () => {
    const user = userEvent.setup();
    const fake = show();
    fake.handle("tagging_download", () => {
      throw appError("download_busy", "Another model is downloading.");
    });
    await user.click(await screen.findByRole("button", { name: w.setUp.button }));
    await yours();
    await waitFor(() => expect(useModelQueue.getState().waiting).toEqual(["clip-base-q8", "florence2-base-q8"]));
    expect(screen.queryByRole("alert")).toBeNull();
    await user.click(screen.getByRole("button", { name: w.queuedCancel("CLIP base") }));
    expect(useModelQueue.getState().waiting).toEqual(["florence2-base-q8"]);
    fake.handle("tagging_download", () => null);
    await finish(fake, "something-else");
    await waitFor(() => expect(useModelQueue.getState().active).toBe("florence2-base-q8"));
  });

  it("goes on downloading after Settings closes", async () => {
    const user = userEvent.setup();
    const fake = show();
    await user.click(await screen.findByRole("button", { name: w.setUp.button }));
    await waitFor(() => expect(calls(fake, "tagging_download")).toHaveLength(1));
    document.body.innerHTML = "";
    await finish(fake, "clip-base-q8");
    await waitFor(() => expect(calls(fake, "tagging_download")).toHaveLength(2));
  });

  it("Birds and animals adds BioCLIP at its pinned commit, then a species tagger", async () => {
    const user = userEvent.setup();
    const fake = show();
    await screen.findByRole("heading", { name: w.title });
    await user.click(card("birds").getByRole("button", { name: w.getLabel("Birds and animals", "BioCLIP") }));
    const list = await yours();
    expect(calls(fake, "tagging_custom_add")).toEqual([{ repo: BIOCLIP, revision: "25d50dd481d6a748ce78c8bc513a420bf7d3d279" }]);
    expect(calls(fake, "tagging_tagger_add")).toEqual([
      { tagger: draft("Birds and animals", "match_words", fakeBioclip().id, { words: "species" }) },
    ]);
    await waitFor(() => expect(calls(fake, "tagging_download")).toEqual([{ model: fakeBioclip().id }]));
    expect(await within(list).findByText("BioCLIP")).toBeInTheDocument();
    expect(jobCards()).toEqual(["tags", "objects", "descriptions", "faces"]);
  });

  it("adds the pinned Objects detector without changing the description job", async () => {
    const user = userEvent.setup();
    const fake = show();
    await screen.findByRole("heading", { name: w.title });
    await user.click(card("objects").getByRole("button", { name: w.getLabel("Objects", "D-FINE small") }));
    await yours();
    expect(calls(fake, "tagging_custom_add")).toEqual([{
      repo: "onnx-community/dfine_s_coco-ONNX", revision: "a3cf03147a9b86c78475139115c8ac142577352d",
    }]);
    expect(calls(fake, "tagging_tagger_add")).toEqual([{ tagger: draft("Objects", "detect", fakeDetector().id) }]);
    await waitFor(() => expect(calls(fake, "tagging_download")).toEqual([{ model: fakeDetector().id }]));
    expect(jobCards()).toEqual(["tags", "descriptions", "birds", "faces"]);
    expect(jobOf({ ...draft("Find", "detect", fakeDetector().id), id: "find", paused: false }, [fakeDetector()])).toBe("objects");
    expect(choicesFor("objects", [fakeDetector()]).map((m) => m.key)).toEqual([fakeDetector().id]);
  });

  it("promises only what the model chosen can name", async () => {
    const user = userEvent.setup();
    show();
    await user.click(await screen.findByRole("button", { name: w.changeLabel("Birds and animals", "BioCLIP") }));
    await user.click(screen.getByRole("radio", { name: "chriamue/bird-species-classifier" }));
    await user.click(screen.getByRole("button", { name: w.choose.use("chriamue/bird-species-classifier") }));
    await screen.findByRole("button", { name: w.changeLabel("Birds and animals", "chriamue/bird-species-classifier") });
    expect(card("birds").getByText(w.models.birdClassifier)).toBeInTheDocument();
    expect(card("birds").queryByText("red admiral")).toBeNull();
    expect(card("birds").queryByText(w.slowStart)).toBeNull();
  });

  it("says why a model could not be added, and adds no job", async () => {
    const user = userEvent.setup();
    const fake = show();
    fake.handle("tagging_custom_add", () => {
      throw appError("model_not_usable", "Couldn't reach Hugging Face.");
    });
    await screen.findByRole("heading", { name: w.title });
    await user.click(card("birds").getByRole("button", { name: /^Get/ }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't reach Hugging Face.");
    expect(calls(fake, "tagging_tagger_add")).toEqual([]);
    expect(calls(fake, "tagging_start")).toEqual([]);
    expect(card("birds").getByRole("button", { name: /^Get/ })).not.toHaveAttribute("aria-busy");
  });
});

describe("Settings → Photo tagging: Change model (issue 329)", () => {
  it("shows only the job's models, with licences, and gives the card the one picked", async () => {
    const user = userEvent.setup();
    const fake = show();
    await user.click(await screen.findByRole("button", { name: w.changeLabel("Tags", "CLIP base") }));
    const group = screen.getByRole("radiogroup", { name: w.choose.models });
    const radios = within(group).getAllByRole("radio");
    expect(radios).toHaveLength(2);
    expect(radios[0]).toHaveAccessibleName(`CLIP base${w.recommended}`);
    expect(radios[0]).toHaveFocus();
    expect(radios[0]).toBeChecked();
    expect(radios[1]).toHaveAccessibleDescription(/434 MB · estimate: 18 min .* · MIT licence/);
    expect(await seriousFindings(document.body)).toEqual([]);
    await user.keyboard("{ArrowDown}");
    await user.click(radios[1]!);
    await user.click(screen.getByRole("button", { name: w.choose.use("CLIP large") }));
    const back = await screen.findByRole("button", { name: w.changeLabel("Tags", "CLIP large") });
    await waitFor(() => expect(back).toHaveFocus());
    expect(calls(fake, "tagging_download")).toEqual([]);
    await user.click(card("tags").getByRole("button", { name: w.getLabel("Tags", "CLIP large") }));
    await waitFor(() => expect(calls(fake, "tagging_download")).toEqual([{ model: "clip-large-q8" }]));
  });

  it("shows the licence of a model that is already downloaded, and opens its text", async () => {
    const user = userEvent.setup();
    const fake = show({ models: { "florence2-large-q8": { state: "ok" } } });
    await user.click(await screen.findByRole("button", { name: w.changeLabel("Descriptions", "Florence-2 base") }));
    const large = screen.getByRole("radio", { name: "Florence-2 large" });
    expect(large).toHaveAccessibleDescription(/832 MB, already downloaded .* MIT licence/);
    await user.click(within(screen.getByRole("dialog", { name: w.choose.title("Descriptions") })).getAllByRole("button", { name: /^MIT licence/ })[1]!);
    expect(calls(fake, "tagging_licence_open")).toEqual([{ licence: "MIT", repo: "owlbum-test/florence2-large-q8" }]);
  });

  it("Escape goes back to the jobs without closing Settings", async () => {
    const user = userEvent.setup();
    setApi(createFakeApi());
    const close = vi.fn();
    render(
      <Dialog open title="Settings" onClose={close}>
        <TaggingSettings />
      </Dialog>,
    );
    await user.click(await screen.findByRole("button", { name: w.changeLabel("Tags", "CLIP base") }));
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.getByRole("button", { name: w.changeLabel("Tags", "CLIP base") })).toHaveFocus());
    expect(close).not.toHaveBeenCalled();
  });

  it("changes a tagger's model, keeps its id, name and options, and tags again", async () => {
    const user = userEvent.setup();
    const own = draft("Paperwork", "match_words", "clip-base-q8", { words: "own", own_words: ["receipt"], threshold: 0.3, max_labels: 4 });
    const fake = show({ taggers: [own] });
    await yours();
    await user.click(screen.getByRole("button", { name: t.menu("Paperwork") }));
    await user.click(screen.getByRole("menuitem", { name: w.changeMenu }));
    expect(screen.getByRole("heading", { name: w.choose.title("Paperwork") })).toBeInTheDocument();
    expect(screen.getByText(w.choose.again)).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: /^CLIP base/ })).toBeChecked();
    expect(screen.getByText(w.choose.inUse)).toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: "CLIP large" }));
    await user.click(screen.getByRole("button", { name: w.choose.use("CLIP large") }));
    await waitFor(() =>
      expect(calls(fake, "tagging_tagger_update")).toEqual([
        { id: "t-000000000001", tagger: { ...own, model_id: "clip-large-q8" } },
      ]),
    );
    await waitFor(() => expect(calls(fake, "tagging_download")).toEqual([{ model: "clip-large-q8" }]));
    expect(calls(fake, "tagging_start")).toHaveLength(1);
    await waitFor(() => expect(screen.getByRole("button", { name: t.menu("Paperwork") })).toHaveFocus());
  });

  it("offers a wildlife model the user made, with its non-commercial licence in words", async () => {
    const user = userEvent.setup();
    const fake = show();
    await user.click(await screen.findByRole("button", { name: w.changeLabel("Birds and animals", "BioCLIP") }));
    expect(screen.getAllByRole("radio")).toHaveLength(2);
    expect(screen.getByRole("heading", { name: w.choose.own })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.add.addFolder }));
    const made = await screen.findByRole("radio", { name: "owlbum-birds-model" });
    await waitFor(() => expect(made).toBeChecked());
    expect(made).toHaveAccessibleDescription(/CC-BY-NC-4\.0 licence.*not for commercial use/);
    await user.click(screen.getByRole("button", { name: w.choose.use("owlbum-birds-model") }));
    await user.click(await screen.findByRole("button", { name: w.startLabel("Birds and animals", "owlbum-birds-model") }));
    await waitFor(() =>
      expect(calls(fake, "tagging_tagger_add")).toEqual([
        { tagger: draft("Birds and animals", "classify", fakeLocalModel().id, { max_labels: 3, look_closer: true }) },
      ]),
    );
  });
});

describe("Settings → Photo tagging: someone who has taggers already (issue 329)", () => {
  it("shows them all under Your jobs and offers only the jobs they lack", async () => {
    const program = { ...draft("Ollama", "local_program", ""), model_id: null };
    program.options.program = { form: "command", program: "tag.exe", args: ["{path}"] };
    const user = userEvent.setup();
    const fake = show({
      taggers: [draft("Description", "describe", "florence2-base-q8"), draft("Keywords", "match_words", "clip-base-q8"), program],
    });
    const list = await yours();
    expect(within(list).getAllByRole("listitem").map((li) => li.querySelector("strong")?.textContent)).toEqual(["Description", "Keywords", "Ollama"]);
    expect(jobCards()).toEqual(["objects", "birds", "faces"]);
    expect(screen.queryByRole("region", { name: w.setUp.title })).toBeNull();
    expect(screen.getByRole("heading", { name: w.another })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t.menu("Ollama") }));
    expect(screen.queryByRole("menuitem", { name: w.changeMenu })).toBeNull();
    // Opening the page changes nothing.
    expect(fake.calls.map((c) => c.command).filter((c) => c !== "tagging_models")).toEqual([]);
  });

  it("Download on a job asks with the licence, then downloads and starts tagging", async () => {
    const user = userEvent.setup();
    const fake = show({ taggers: [draft("Keywords", "match_words", "clip-base-q8")] });
    await yours();
    await user.click(screen.getByRole("button", { name: t.download }));
    const strip = screen.getByRole("group", { name: t.confirm("CLIP base", "156 MB") });
    expect(within(strip).getByRole("button", { name: /^MIT licence/ })).toBeInTheDocument();
    await user.click(within(strip).getByRole("button", { name: t.download }));
    await waitFor(() => expect(calls(fake, "tagging_start")).toHaveLength(1));
    expect(calls(fake, "tagging_download")).toEqual([{ model: "clip-base-q8" }]);
  });

  it("says how far the album is, and starts it", async () => {
    const user = userEvent.setup();
    const fake = show({ taggers: [draft("Keywords", "match_words", "clip-base-q8")], models: { "clip-base-q8": { state: "ok" } } });
    act(() => useTaggingStore.setState({ progress: { ...idleProgress, total: 2140, done: 40 } }));
    await yours();
    await user.click(screen.getByRole("button", { name: w.status.start }));
    expect(calls(fake, "tagging_start")).toHaveLength(1);
    act(() => useTaggingStore.setState({ progress: { ...idleProgress, total: 2140, done: 2140, started: true } }));
    expect(screen.getByText("2,140 photos done.")).toBeInTheDocument();
  });
});

describe("what the jobs work out", () => {
  const models = [...fakeModelsState().models, fakeBioclip(), fakeLocalModel()];
  const tagger = (d: TaggerDraft) => ({ ...d, id: "x", paused: false });

  it("recommends one model a job, and keeps species models out of Tags", () => {
    for (const job of ["tags", "descriptions", "birds"] as const) {
      expect(choicesFor(job, models).filter((c) => c.recommended)).toHaveLength(1);
    }
    expect(choicesFor("tags", models).map((c) => c.key)).toEqual(["clip-base-q8", "clip-large-q8"]);
    expect(choicesFor("birds", models).map((c) => c.label)).toEqual(["BioCLIP", "chriamue/bird-species-classifier", "owlbum-birds-model"]);
  });

  it("tells which job a tagger does", () => {
    const own = tagger(draft("Mine", "match_words", "clip-base-q8", { words: "own", own_words: ["x"] }));
    expect(jobOf(own, models)).toBe("tags");
    expect(hasJob("tags", [own], models)).toBe(false);
    expect(hasJob("tags", [tagger(draft("K", "match_words", "clip-base-q8"))], models)).toBe(true);
    expect(hasJob("birds", [tagger(draft("S", "match_words", "clip-base-q8", { words: "species" }))], models)).toBe(true);
    expect(hasJob("birds", [tagger(draft("Plants", "classify", "hf-someone-plants-12345678"))], models)).toBe(false);
  });

  it("drops a threshold only when the method changes", () => {
    const species = tagger(draft("S", "match_words", fakeBioclip().id, { words: "species", threshold: 0.4, max_labels: 2 }));
    expect(changedModel(species, fakeLocalModel()).options).toMatchObject({ words: null, threshold: null, max_labels: 2 });
  });

  it("writes licences as people do, and knows the non-commercial ones", () => {
    expect(["MIT", "mit", "apache-2.0", "BSD-3-Clause", "bsd-3-clause", "cc-by-nc-4.0", "openrail"].map(licenceName)).toEqual([
      "MIT",
      "MIT",
      "Apache-2.0",
      "BSD-3-Clause",
      "BSD-3-Clause",
      "CC-BY-NC-4.0",
      "openrail",
    ]);
    expect([null, "", "Not stated"].map(licenceName)).toEqual([null, null, null]);
    expect(["cc-by-nc-4.0", "CC-BY-NC-SA-4.0", "some-non-commercial-licence"].every(nonCommercial)).toBe(true);
    expect(["mit", "cc-by-4.0", "ncsa", null].some(nonCommercial)).toBe(false);
  });

  it("links each licence of a model made of two", () => {
    render(<LicenceNote licence="MIT AND Apache-2.0" repo="a/b" />);
    expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual([
      expect.stringContaining("MIT licence"),
      expect.stringContaining("Apache-2.0 licence"),
    ]);
  });
});
