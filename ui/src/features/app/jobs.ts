// The jobs of Settings → Photo tagging (docs/07-tagging.md, "Settings →
// Photo tagging"; issue 329): which models do each job, which one is
// recommended, and the tagger a job makes. Nothing here draws anything.

import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { Tagger } from "../../api/bindings/Tagger";
import type { TaggerDraft } from "../../api/bindings/TaggerDraft";
import { taggingSettingsText as t } from "../../text/app";
import { draftOf, formFor, formOf, freeName, modelsOf, withModel } from "./taggers";

/** A question a user can ask about their photos. */
export type JobId = "tags" | "objects" | "descriptions" | "birds" | "faces";

/** The jobs, in the order shown. */
export const JOBS: readonly JobId[] = ["tags", "objects", "descriptions", "birds", "faces"];

/** What Set up recommended gives; the others are one click away. */
export const RECOMMENDED: readonly JobId[] = ["tags", "descriptions"];

/** A model on Hugging Face that Owlbum offers for a job, at the commit it was tried at (docs/07, "Verified model"). */
interface Offered {
  repo: string;
  revision: string;
  bytes: number;
  licence: string;
}

const BIOCLIP: Offered = {
  repo: "jsteinshouer/trail-bingo-bioclip-onnx",
  revision: "25d50dd481d6a748ce78c8bc513a420bf7d3d279",
  bytes: 302_697_006,
  licence: "MIT",
};

const DFINE: Offered = {
  repo: "onnx-community/dfine_s_coco-ONNX",
  revision: "a3cf03147a9b86c78475139115c8ac142577352d",
  bytes: 41_542_297,
  licence: "Apache-2.0",
};

const BIRD_CLASSIFIER: Offered = {
  repo: "chriamue/bird-species-classifier",
  revision: "c8b211833491b1032250462c2b7e53e02f4de336",
  bytes: 33_774_613,
  licence: "MIT",
};

/** One model a job can use. */
export interface Choice {
  /** The model's id, or its repository while it is not in Owlbum's list yet. */
  key: string;
  label: string;
  note: string;
  bytes: number;
  licence: string;
  repo: string;
  /** Seconds a photo, when they were measured: a built-in model only. */
  seconds: number | null;
  recommended: boolean;
  /** Reads the species list before its first photo. */
  slowStart: boolean;
  /** The model in Owlbum's list; null until it is added from Hugging Face with `revision`. */
  model: ModelInfo | null;
  revision: string | null;
}

/** True when the model must be downloaded, in whole or in part, before it can run. */
export function needsDownload(m: ModelInfo): boolean {
  return m.state === "absent" || m.state === "partial" || m.state === "damaged";
}

/** The same for a choice, which may not be in Owlbum's list yet. */
export function toDownload(c: Choice): boolean {
  return c.model === null || needsDownload(c.model);
}

/** The seconds a photo takes, or null: an added model's figure is a placeholder, not a measurement. */
export function measuredSeconds(m: ModelInfo): number | null {
  return m.local || m.id.startsWith("hf-") ? null : m.seconds_per_photo;
}

/** The models with a name where the repository's says little: BioCLIP. */
export function named(models: readonly ModelInfo[]): ModelInfo[] {
  return models.map((m) => (!m.local && m.repo === BIOCLIP.repo ? { ...m, label: t.jobs.bioclip }
    : !m.local && m.repo === DFINE.repo ? { ...m, label: t.jobs.dfine } : m));
}

function choiceOf(m: ModelInfo, note: string, recommended = false): Choice {
  return {
    key: m.id,
    label: m.label,
    note,
    bytes: m.bytes,
    licence: m.licence,
    repo: m.repo,
    seconds: measuredSeconds(m),
    recommended,
    slowStart: m.words === "species",
    model: m,
    revision: null,
  };
}

/** A model Owlbum offers from Hugging Face: the added one when the user has it. */
function offered(o: Offered, models: readonly ModelInfo[], label: string, note: string, recommended: boolean, slowStart: boolean): Choice {
  const have = models.find((m) => m.repo === o.repo && !m.local);
  if (have !== undefined) return { ...choiceOf(have, note, recommended), label };
  return { key: o.repo, label, note, bytes: o.bytes, licence: o.licence, repo: o.repo, seconds: null, recommended, slowStart, model: null, revision: o.revision };
}

/** The models that can do `job`, the recommended one first, then smaller first, then those the user added. */
export function choicesFor(job: JobId, models: readonly ModelInfo[]): Choice[] {
  const w = t.jobs.models;
  if (job === "objects") {
    return [offered(DFINE, models, t.jobs.dfine, w.dfine, true, false),
      ...models.filter((m) => m.method === "detect" && (m.local || m.repo !== DFINE.repo)).map((m) => choiceOf(m, w.added))];
  }
  if (job === "birds") {
    const known = [BIOCLIP.repo, BIRD_CLASSIFIER.repo];
    const added = models.filter(
      (m) => (m.method === "classify" || (m.method === "match_words" && m.words === "species")) && (m.local || !known.includes(m.repo)),
    );
    return [
      offered(BIOCLIP, models, t.jobs.bioclip, w.bioclip, true, true),
      offered(BIRD_CLASSIFIER, models, BIRD_CLASSIFIER.repo, w.birdClassifier, false, false),
      ...added.map((m) => choiceOf(m, w.added)),
    ];
  }
  if (job === "faces") {
    return modelsOf(models, "find_faces").map((m) => choiceOf(m, w["yunet-2023mar"], m.id === "yunet-2023mar"));
  }
  const own = job === "tags" ? "clip-base-q8" : "florence2-base-q8";
  const notes: Record<string, string> = w;
  return modelsOf(models, job === "tags" ? "match_words" : "describe")
    .filter((m) => m.words !== "species")
    .map((m) => choiceOf(m, notes[m.id] ?? w.added, m.id === own))
    .sort((a, b) => Number(b.recommended) - Number(a.recommended) || a.bytes - b.bytes);
}

/** The recommended model of a job. */
export function recommendedFor(job: JobId, models: readonly ModelInfo[]): Choice | undefined {
  return choicesFor(job, models).find((c) => c.recommended);
}

/** The word list a Match words tagger uses: its own choice, else its model's. */
function wordsOf(x: Tagger, models: readonly ModelInfo[]): string | null {
  return x.options.words ?? models.find((m) => m.id === x.model_id)?.words ?? null;
}

/** The job whose models a tagger can change between; null for a Local program. */
export function jobOf(x: Tagger, models: readonly ModelInfo[]): JobId | null {
  switch (x.method) {
    case "describe":
      return "descriptions";
    case "match_words":
      return wordsOf(x, models) === "species" ? "birds" : "tags";
    case "classify":
      return "birds";
    case "detect":
      return "objects";
    case "find_faces":
      return "faces";
    case "local_program":
      return null;
  }
}

/**
 * True when one of the taggers already does `job`, so it is not offered
 * again. A tagger for own words is not Tags, and a classifier the user
 * found may name plants, so it does not stand for Birds and animals.
 */
export function hasJob(job: JobId, taggers: readonly Tagger[], models: readonly ModelInfo[]): boolean {
  return taggers.some((x) => {
    if (jobOf(x, models) !== job) return false;
    if (job === "tags") return wordsOf(x, models) !== "own";
    if (x.method !== "classify") return true;
    const m = models.find((i) => i.id === x.model_id);
    return m !== undefined && (m.local || m.repo === BIRD_CLASSIFIER.repo);
  });
}

/** The tagger a job makes with `model`: the job's name, and the defaults of its method. */
export function jobDraft(job: JobId, model: ModelInfo, taggers: readonly Tagger[]): TaggerDraft {
  const blank = { ...formFor("blank", [model], taggers), name: freeName(t.jobs.job[job].label, taggers) };
  // A wildlife model the user made is used as the Birds template uses it (issue 310).
  const own = job === "birds" && model.local ? { closer: true, maxLabels: "3" } : {};
  return draftOf(withModel({ ...blank, ...own }, model.id, [model]));
}

/** A tagger with another model: its name and options stay, except a threshold of another method, whose scale differs. */
export function changedModel(x: Tagger, model: ModelInfo): TaggerDraft {
  const form = withModel(formOf(x), model.id, [model]);
  return draftOf(form.method === x.method ? form : { ...form, threshold: "" });
}
