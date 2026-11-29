import type { TaggingCommands } from "../bindings/tagging";
import type { HfSearch } from "../bindings/HfSearch";
import type { ModelInfo } from "../bindings/ModelInfo";
import type { ModelsState } from "../bindings/ModelsState";
import type { TaggingProgress } from "../bindings/TaggingProgress";
import type { AreaHandlers } from "./types";
import type { AppError } from "../bindings/AppError";

/** One catalogue model as Settings lists it, not downloaded. */
function model(
  id: string,
  part: ModelInfo["part"],
  size: ModelInfo["size"],
  label: string,
  bytes: number,
  speed: number,
): ModelInfo {
  return {
    id,
    part,
    size,
    label,
    bytes,
    licence: "MIT",
    seconds_per_photo: speed,
    state: "absent",
    bytes_present: 0,
    repo: `owlbum-test/${id}`,
  };
}

/** A custom species model as Add answers it, not downloaded. */
export function fakeCustomModel(repo: string, bytes = 33_774_613, licence = "mit"): ModelInfo {
  return {
    id: `hf-${repo.toLowerCase().replace(/[^a-z0-9]/g, "-")}-c8b21183`,
    part: "species",
    size: "smaller",
    label: repo,
    bytes,
    licence,
    seconds_per_photo: 0.1,
    state: "absent",
    bytes_present: 0,
    repo,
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

/** The four catalogue models, none downloaded. */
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
  model("clip-base-q8", "keywords", "smaller", "CLIP base", 155_851_446, 0.1),
  model("clip-large-q8", "keywords", "larger", "CLIP large", 434_215_233, 0.5),
];

/** Tagging with no model chosen: nothing to count. */
export const idleProgress: TaggingProgress = {
  total: 0,
  done: 0,
  failed: 0,
  paused: false,
  running: false,
  not_working: [],
  problem: null,
  runtime_missing: false,
};

/** The models state with nothing downloaded and both parts Off. */
export function fakeModelsState(): ModelsState {
  return {
    models: fakeModels.map((m) => ({ ...m })),
    settings: { describe: null, keywords: null, species: null },
    not_working: [],
    downloading: null,
    error: null,
  };
}

/** The fake backend's `tagging_` commands: no model is installed, so tagging is off. */
export const taggingHandlers: AreaHandlers<TaggingCommands> = {
  tagging_models: () => fakeModelsState(),
  tagging_download: () => null,
  tagging_download_cancel: () => null,
  tagging_remove: () => null,
  tagging_set: ({ describe, keywords, species }) => ({ describe, keywords, species }),
  tagging_hf_search: () => fakeHfSearch(),
  tagging_custom_add: ({ repo }) => fakeCustomModel(repo),
  tagging_status: () => ({ ...idleProgress }),
  tagging_pause: () => null,
  tagging_restart: () => null,
  tagging_retry_failed: () => ({ cleared: 0 }),
  tagging_focus: () => null,
  tagging_runtime_download: () => null,
  tagging_runtime_download_cancel: () => null,
  tagging_regenerate: () => {
    const e: AppError = {
      code: "no_describe_model",
      message: "There is no working descriptions model. Choose one in Settings.",
    };
    throw e;
  },
};
