import type { TaggingCommands } from "../bindings/tagging";
import type { HfSearch } from "../bindings/HfSearch";
import type { ModelInfo } from "../bindings/ModelInfo";
import type { ModelsState } from "../bindings/ModelsState";
import type { TaggingProgress } from "../bindings/TaggingProgress";
import type { AreaHandlers } from "./types";
import type { AppError } from "../bindings/AppError";
import type { Tagger } from "../bindings/Tagger";
import type { TaggerDraft } from "../bindings/TaggerDraft";
import type { TaggerList } from "../bindings/TaggerList";

/** One catalogue model as Settings lists it, not downloaded. */
function model(
  id: string,
  method: ModelInfo["method"],
  size: ModelInfo["size"],
  label: string,
  bytes: number,
  speed: number,
): ModelInfo {
  return {
    id,
    method,
    words: method === "match_words" ? "keywords" : null,
    makes_vectors: method === "match_words",
    size,
    label,
    bytes,
    licence: "MIT",
    seconds_per_photo: speed,
    state: "absent",
    bytes_present: 0,
    repo: `owlbum-test/${id}`,
    local: false,
  };
}

/** A custom species model as Add answers it, not downloaded. */
export function fakeCustomModel(repo: string, bytes = 33_774_613, licence = "mit"): ModelInfo {
  return {
    id: `hf-${repo.toLowerCase().replace(/[^a-z0-9]/g, "-")}-c8b21183`,
    method: "classify",
    words: null,
    makes_vectors: false,
    size: "smaller",
    label: repo,
    bytes,
    licence,
    seconds_per_photo: 0.1,
    state: "absent",
    bytes_present: 0,
    repo,
    local: false,
  };
}

const BIOCLIP = "jsteinshouer/trail-bingo-bioclip-onnx";
const DFINE = "onnx-community/dfine_s_coco-ONNX";

/** The recommended D-FINE detector, offered without measured speed. */
export function fakeDetector(): ModelInfo {
  return { ...fakeCustomModel(DFINE, 41_542_297, "apache-2.0"),
    id: "hf-onnx-community-dfine-s-coco-onnx-a3cf0314", method: "detect" };
}

const customModel = (repo: string) => repo === BIOCLIP ? fakeBioclip() : repo === DFINE ? fakeDetector() : fakeCustomModel(repo);

/** BioCLIP as Add answers it: a CLIP species model, not downloaded (issue 329). */
export function fakeBioclip(): ModelInfo {
  return {
    ...fakeCustomModel(BIOCLIP, 302_697_006),
    id: "hf-jsteinshouer-trail-bingo-bioclip-onnx-25d50dd4",
    method: "match_words",
    words: "species",
    makes_vectors: true,
  };
}

/** A model added from a folder on this computer (issue 310): copied in, so ready at once. */
export function fakeLocalModel(name = "owlbum-birds-model"): ModelInfo {
  return {
    ...fakeCustomModel(name, 1_271_141_574, "cc-by-nc-4.0"),
    id: `local-${name}-0f3a9c21`,
    state: "ok",
    bytes_present: 1_271_141_574,
    local: true,
  };
}

/** A search for birds: two models Owlbum can run, one it cannot. */
export function fakeHfSearch(): HfSearch {
  const rev = "c8b211833491b1032250462c2b7e53e02f4de336";
  return {
    models: [
      {
        repo: "chriamue/bird-species-classifier",
        revision: rev,
        downloads: 216_360,
        likes: 28,
        licence: "mit",
        bytes: 33_774_613,
        why_not: null,
        added: false,
      },
      {
        repo: "dennisjooo/Birds-Classifier-EfficientNetB2",
        revision: "4748f6dd9363f45dd2b3ddeb3d5714f54932f7e9",
        downloads: 339,
        likes: 25,
        licence: "apache-2.0",
        bytes: null,
        why_not: null,
        added: false,
      },
      {
        repo: "dima806/bird_species_image_detection",
        revision: "0123456789abcdef0123456789abcdef01234567",
        downloads: 1_200,
        likes: 3,
        licence: "apache-2.0",
        bytes: null,
        why_not: "it has no ONNX file",
        added: false,
      },
    ],
  };
}

/** The catalogue's models, none downloaded. */
export const fakeModels: readonly ModelInfo[] = [
  model(
    "florence2-base-q8",
    "describe",
    "smaller",
    "Florence-2 base",
    277_470_179,
    6,
  ),
  model(
    "florence2-large-q8",
    "describe",
    "larger",
    "Florence-2 large",
    832_001_774,
    20,
  ),
  model("clip-base-q8", "match_words", "smaller", "CLIP base", 155_851_446, 0.1),
  model("clip-large-q8", "match_words", "larger", "CLIP large", 434_215_233, 0.5),
  model("yunet-sface", "find_faces", "smaller", "YuNet and SFace", 38_928_942, 0.2),
];

/** Tagging with no model chosen: nothing to count. */
export const idleProgress: TaggingProgress = {
  total: 0,
  done: 0,
  failed: 0,
  paused: false,
  started: false,
  running: false,
  not_working: [],
  problem: null,
  runtime_missing: false,
  step: null,
};

/** A tagger list holding `taggers`. */
export function fakeTaggerList(taggers: Tagger[] = []): TaggerList {
  return { taggers, meaning: null, meaning_choice: null };
}

/** A tagger with no options. */
export function fakeTagger(id: string, name: string, method: Tagger["method"], model: string): Tagger {
  return {
    id,
    name,
    method,
    model_id: model,
    options: { words: null, own_words: [], threshold: null, max_labels: null, program: null, time_limit: null, look_closer: false },
    paused: false,
  };
}

/** The models state with nothing downloaded and the given taggers (none by default). */
export function fakeModelsState(taggers: Tagger[] = []): ModelsState {
  return {
    models: fakeModels.map((m) => ({ ...m })),
    taggers: fakeTaggerList(taggers),
    not_working: [],
    downloading: null,
    error: null,
  };
}

/** The ids a new tagger takes when it does the job of a part of earlier versions (docs/07-tagging.md, "Taggers"). */
function fixedId(d: TaggerDraft): string | undefined {
  if (d.method === "describe") return "describe";
  if (d.method === "classify") return "species";
  if (d.method === "match_words" && d.options.words === null) return "keywords";
  return undefined;
}

/** The search's filter words, which no tagger may be named (the fake's copy of the Rust check). */
const SEARCH_KEYS = [
  "star", "shape", "hidden", "from", "to", "folder", "has", "is", "tag", "object", "person", "kind", "no", "format",
];

/** Refuses a draft's name as `tagging_tagger_add` and `_update` do (docs/07-tagging.md, "Taggers"). */
function checkName(d: TaggerDraft, others: Tagger[]): void {
  const name = d.name.trim();
  const refuse = (message: string): never => {
    const e: AppError = { code: "tagger_invalid", message, details: { field: "name" } };
    throw e;
  };
  if (name === "") refuse("Give the tagger a name.");
  if ([...name].length > 60) refuse("A tagger's name can be at most 60 characters.");
  if (/[:"]/.test(name)) refuse("A tagger's name can't hold a colon or a quotation mark.");
  if (SEARCH_KEYS.includes(name.toLowerCase())) refuse(`${name} is a search word; choose another name for the tagger.`);
  if (others.some((t) => t.name.toLowerCase() === name.toLowerCase())) refuse(`There is already a tagger called ${name}.`);
}

/**
 * The fake backend's `tagging_` commands: no model is installed, so tagging
 * is off. Each fake backend keeps its own tagger list.
 */
export function createTaggingFake(): AreaHandlers<TaggingCommands> {
  let taggers: Tagger[] = [];
  let meaning: string | null = null;
  let next = 0;
  /** The models added from Hugging Face or a folder. */
  let added: ModelInfo[] = [];
  const add = (m: ModelInfo): ModelInfo => {
    added = [...added.filter((x) => x.id !== m.id), m];
    return { ...m };
  };
  const list = (): TaggerList => ({
    taggers: taggers.map((t) => ({ ...t })),
    meaning: meaning ?? taggers.find((t) => t.method === "match_words" && !t.paused)?.id ?? null,
    meaning_choice: meaning,
  });
  const find = (id: string): Tagger => {
    const t = taggers.find((x) => x.id === id);
    if (t === undefined) {
      const e: AppError = { code: "no_such_tagger", message: "That tagger is not in the list." };
      throw e;
    }
    return t;
  };
  const fill = (t: Tagger, d: TaggerDraft): Tagger => ({
    ...t,
    name: d.name.trim(),
    method: d.method,
    model_id: d.model_id,
    options: { ...d.options },
  });
  return {
    tagging_models: () => {
      const state = fakeModelsState();
      return { ...state, models: [...state.models, ...added.map((m) => ({ ...m }))], taggers: list() };
    },
    tagging_download: () => null,
    tagging_download_cancel: () => null,
    tagging_remove: ({ model }) => {
      taggers = taggers.filter((t) => t.model_id !== model);
      added = added.filter((m) => m.id !== model);
      return null;
    },
    tagging_taggers: () => list(),
    tagging_tagger_add: ({ tagger }) => {
      checkName(tagger, taggers);
      const fixed = fixedId(tagger);
      const id =
        fixed !== undefined && !taggers.some((t) => t.id === fixed)
          ? fixed
          : `t-${(++next).toString(16).padStart(12, "0")}`;
      taggers = [...taggers, fill(fakeTagger(id, "", tagger.method, ""), tagger)];
      return list();
    },
    tagging_tagger_update: ({ id, tagger }) => {
      const t = find(id);
      checkName(tagger, taggers.filter((x) => x !== t));
      taggers = taggers.map((x) => (x === t ? fill(x, tagger) : x));
      return list();
    },
    tagging_tagger_remove: ({ id }) => {
      find(id);
      taggers = taggers.filter((t) => t.id !== id);
      if (meaning === id) meaning = null;
      return list();
    },
    tagging_tagger_move: ({ id, to }) => {
      const t = find(id);
      const rest = taggers.filter((x) => x !== t);
      rest.splice(Math.min(to, rest.length), 0, t);
      taggers = rest;
      return list();
    },
    tagging_tagger_pause: ({ id, paused }) => {
      const t = find(id);
      taggers = taggers.map((x) => (x === t ? { ...x, paused } : x));
      return list();
    },
    tagging_tagger_meaning: ({ id }) => {
      if (id !== null) find(id);
      meaning = id;
      return list();
    },
    tagging_program_test: ({ tagger }) => {
      const p = tagger.options.program;
      const where = p === null ? "" : p.form === "command" ? p.program : p.url;
      if (where.includes("fail")) {
        const e: AppError = { code: "program_failed", message: "The program ended with code 3: the model file is missing" };
        throw e;
      }
      return { text: "A fake photo.", labels: [{ label: "fake", score: 1 }, { label: "test", score: 0.5 }] };
    },
  tagging_hf_search: () => fakeHfSearch(),
  tagging_model_inspect: ({ source }) => {
    const repo = source.replace(/^https:\/\/(huggingface\.co|hf\.co)\//, "").split("/").slice(0, 2).join("/");
    return { model: customModel(repo), revision: repo === DFINE ? "a3cf03147a9b86c78475139115c8ac142577352d" : "c8b211833491b1032250462c2b7e53e02f4de336", folder: null };
  },
  tagging_model_folder_inspect: () => ({ model: { ...fakeLocalModel(), state: "absent", bytes_present: 0 }, revision: "0f3a9c2100000000000000000000000000000000", folder: "C:/models/birds" }),
  tagging_model_folder_add: () => add(fakeLocalModel()),
  tagging_custom_add: ({ repo }) => add(customModel(repo)),
  tagging_custom_add_folder: () => add(fakeLocalModel()),
  tagging_licence_open: () => null,
  tagging_status: () => ({ ...idleProgress }),
  tagging_pause: () => null,
  tagging_start: () => null,
  tagging_restart: () => null,
  tagging_retry_failed: () => ({ cleared: 0 }),
  tagging_focus: () => null,
  tagging_runtime_download: () => null,
  tagging_runtime_download_cancel: () => null,
  tagging_rerun: () => {
    throw { code: "model_load_failed", message: "This output is not ready. Download or resume it in Settings." };
  },
  tagging_regenerate: () => {
    const e: AppError = {
      code: "no_describe_model",
      message: "There is no working descriptions model. Choose one in Settings.",
    };
    throw e;
  },
  };
}

/** The default `tagging_` handlers; each fake backend makes its own list with {@link createTaggingFake}. */
export const taggingHandlers: AreaHandlers<TaggingCommands> = createTaggingFake();
