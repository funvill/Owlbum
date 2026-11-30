// What the tagger list in Settings works out without drawing anything
// (docs/07-tagging.md, "Settings → Photo tagging"; issue 284).

import type { Method } from "../../api/bindings/Method";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { Tagger } from "../../api/bindings/Tagger";
import type { TaggerDraft } from "../../api/bindings/TaggerDraft";
import type { WordList } from "../../api/bindings/WordList";
import { taggingSettingsText as t } from "../../text/app";

/** A model's size: "1.3 GB" from 1,000,000,000 bytes, "277 MB" from 10 MB, "4.2 MB" below. */
export function modelSize(bytes: number): string {
  if (bytes >= 1_000_000_000) return `${(bytes / 1_000_000_000).toFixed(1)} GB`;
  const mb = bytes / 1_000_000;
  return mb >= 10 ? `${Math.round(mb)} MB` : `${mb.toFixed(1)} MB`;
}

/** "less than a second a photo", or "about 6 s a photo". */
export function modelSpeed(seconds: number): string {
  return seconds < 1 ? t.lessThanASecond : t.aboutSeconds(Math.round(seconds));
}

/** The methods a tagger can be given here; Local program is issue 286. */
export const METHODS: readonly Method[] = ["describe", "match_words", "classify"];

/** The templates of Add tagger…, in the order shown. */
export type TemplateId = "description" | "objects" | "keywords" | "species" | "own" | "blank";
export const TEMPLATES: readonly TemplateId[] = ["description", "objects", "keywords", "species", "own", "blank"];

/** What the Add tagger form holds; numbers stay text until the tagger is saved. */
export interface TaggerForm {
  name: string;
  method: Method;
  /** A model id, or "" when none is chosen. */
  model: string;
  words: WordList | null;
  own: string;
  threshold: string;
  maxLabels: string;
}

/** The word lists a Match words model can use: CLIP the keywords or own words, a species model its list. */
export function listsFor(model: ModelInfo | undefined): WordList[] {
  if (model === undefined || model.method !== "match_words") return [];
  return model.words === "species" ? ["species"] : ["keywords", "own"];
}

/** The models of a method, installed ones first, then smaller first. */
export function modelsOf(models: readonly ModelInfo[], method: Method): ModelInfo[] {
  const rank = (m: ModelInfo) => (m.state === "ok" ? 0 : 2) + (m.size === "smaller" ? 0 : 1);
  return models.filter((m) => m.method === method).sort((a, b) => rank(a) - rank(b));
}

/** A name not yet in the list: `base`, else "base 2", "base 3"… */
export function freeName(base: string, taggers: readonly Tagger[]): string {
  if (base === "") return "";
  const taken = (n: string) => taggers.some((x) => x.name.toLowerCase() === n.toLowerCase());
  if (!taken(base)) return base;
  let i = 2;
  while (taken(`${base} ${i}`)) i += 1;
  return `${base} ${i}`;
}

/** The form a template starts with. */
export function formFor(template: TemplateId, models: readonly ModelInfo[], taggers: readonly Tagger[]): TaggerForm {
  const first = (method: Method, pick: (m: ModelInfo) => boolean = () => true) =>
    modelsOf(models, method).find(pick);
  const blank: TaggerForm = {
    name: "",
    method: "describe",
    model: "",
    words: null,
    own: "",
    threshold: "",
    maxLabels: "",
  };
  const name = freeName(template === "blank" ? "" : t.add.template[template].label, taggers);
  switch (template) {
    case "description":
    case "objects":
      return { ...blank, name, method: "describe", model: first("describe")?.id ?? "" };
    case "keywords":
    case "own": {
      const clip = first("match_words", (m) => m.words === "keywords");
      return { ...blank, name, method: "match_words", model: clip?.id ?? "", words: template === "own" ? "own" : "keywords" };
    }
    case "species": {
      // A species model already added, else none: the form opens the Hugging Face search.
      const installed = (m: ModelInfo) => m.state === "ok";
      const clip = first("match_words", (m) => m.words === "species" && installed(m));
      const classifier = first("classify", installed) ?? first("classify");
      if (clip !== undefined && classifier?.state !== "ok") {
        return { ...blank, name, method: "match_words", model: clip.id, words: "species" };
      }
      return { ...blank, name, method: "classify", model: classifier?.id ?? "" };
    }
    case "blank":
      return blank;
  }
}

/** The form after its method changes: the method's first model and that model's list. */
export function withMethod(form: TaggerForm, method: Method, models: readonly ModelInfo[]): TaggerForm {
  const model = modelsOf(models, method)[0];
  return { ...form, method, model: model?.id ?? "", words: listsFor(model)[0] ?? null };
}

/** The form after its model changes: a list the new model cannot use falls back to its own. */
export function withModel(form: TaggerForm, id: string, models: readonly ModelInfo[]): TaggerForm {
  const model = models.find((m) => m.id === id);
  const lists = listsFor(model);
  const words = form.words !== null && lists.includes(form.words) ? form.words : (lists[0] ?? null);
  return { ...form, model: id, method: model?.method ?? form.method, words };
}

/** The own words typed: split at commas and new lines, trimmed, without empties. */
export function ownWords(text: string): string[] {
  return text
    .split(/[,\n]/)
    .map((w) => w.trim())
    .filter((w) => w !== "");
}

/** A problem with the form, by field, that the page can see before asking Owlbum. */
export type FormProblems = Partial<Record<"name" | "model" | "threshold" | "max_labels", string>>;

/** Checks what the page can: a name, not one already in the list, a model, and the numbers. The rest is Owlbum's check. */
export function formProblems(form: TaggerForm, taggers: readonly Tagger[]): FormProblems {
  const out: FormProblems = {};
  const name = form.name.trim();
  if (name === "") out.name = t.add.needsName;
  else if (taggers.some((x) => x.name.toLowerCase() === name.toLowerCase())) out.name = t.add.nameTaken(name);
  if (form.model === "") out.model = t.add.needsModel;
  if (form.method !== "describe") {
    if (form.threshold.trim() !== "") {
      const n = Number(form.threshold);
      if (!(Number.isFinite(n) && n > 0 && n <= 1)) out.threshold = t.add.badThreshold;
    }
    if (form.maxLabels.trim() !== "") {
      const n = Number(form.maxLabels);
      if (!(Number.isInteger(n) && n >= 1 && n <= 100)) out.max_labels = t.add.badMaxLabels;
    }
  }
  return out;
}

/** The draft `tagging_tagger_add` takes. A blank number is null: the model's or method's default. */
export function draftOf(form: TaggerForm): TaggerDraft {
  const matching = form.method === "match_words";
  const describing = form.method === "describe";
  return {
    name: form.name.trim(),
    method: form.method,
    model_id: form.model === "" ? null : form.model,
    options: {
      words: matching ? form.words : null,
      own_words: matching && form.words === "own" ? ownWords(form.own) : [],
      threshold: describing || form.threshold.trim() === "" ? null : Number(form.threshold),
      max_labels: describing || form.maxLabels.trim() === "" ? null : Number(form.maxLabels),
    },
  };
}

/** A tagger's draft with only its name changed (Rename). */
export function renamed(x: Tagger, name: string): TaggerDraft {
  return { name, method: x.method, model_id: x.model_id, options: x.options };
}

/** Whether a tagger can serve search by meaning: Match words on a model that keeps vectors. */
export function canMean(x: Tagger, models: readonly ModelInfo[]): boolean {
  return x.method === "match_words" && models.some((m) => m.id === x.model_id && m.makes_vectors);
}
