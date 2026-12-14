// What the tagger list in Settings works out without drawing anything
// (docs/07-tagging.md, "Settings → Photo tagging"; issue 284).

import type { Method } from "../../api/bindings/Method";
import type { Program } from "../../api/bindings/Program";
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

/** The methods a tagger can be given here. */
export const METHODS: readonly Method[] = ["describe", "match_words", "detect", "find_faces", "classify", "local_program"];

/** The templates of Add tagger…, in the order shown. */
export type TemplateId = "description" | "objects" | "keywords" | "species" | "birds" | "own" | "program" | "blank";
export const TEMPLATES: readonly TemplateId[] = ["description", "objects", "keywords", "species", "birds", "own", "program", "blank"];

/** How a Local program is reached: a command, or an address on this computer. */
export type ProgramForm = "command" | "endpoint";

/** What the Add tagger form holds; numbers stay text until the tagger is saved. */
export interface TaggerForm {
  name: string;
  method: Method;
  /** A model id, or "" when none is chosen (always "" for a Local program). */
  model: string;
  words: WordList | null;
  own: string;
  threshold: string;
  maxLabels: string;
  /** Local program: a command or an address. */
  form: ProgramForm;
  /** Local program, command: the executable. */
  command: string;
  /** Local program, command: the arguments, one per line. */
  args: string;
  /** Local program, address: the URL. */
  url: string;
  /** Local program, address: the JSON body template, or "" for Owlbum's own. */
  body: string;
  /** Local program: the time limit in seconds, or "" for the default. */
  timeLimit: string;
  /** Classify: Look closer (issue 310). */
  closer: boolean;
}

/** The word lists a Match words model can use: every CLIP model takes every list (issue 290), its own list first. */
export function listsFor(model: ModelInfo | undefined): WordList[] {
  if (model === undefined || model.method !== "match_words") return [];
  return model.words === "species" ? ["species", "keywords", "own"] : ["keywords", "own", "species"];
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
    form: "command",
    command: "",
    args: "{path}",
    url: "",
    body: "",
    timeLimit: "",
    closer: false,
  };
  const name = freeName(template === "blank" ? "" : t.add.template[template].label, taggers);
  switch (template) {
    case "description":
      return { ...blank, name, method: "describe", model: first("describe")?.id ?? "" };
    case "objects": {
      const detector = first("detect");
      return detector === undefined ? { ...blank, name, method: "describe", model: first("describe")?.id ?? "" }
        : { ...blank, name, method: "detect", model: detector.id };
    }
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
    case "birds": {
      // A model added from this computer, else none: the form offers Add from this computer (issue 310).
      const added = first("classify", (m) => m.local && m.state === "ok");
      return { ...blank, name, method: "classify", model: added?.id ?? "", maxLabels: "3", closer: true };
    }
    case "program":
      return { ...blank, name, method: "local_program" };
    case "blank":
      return blank;
  }
}

/** The form an existing tagger opens with in Edit… (issue 294): its own values, blank where it takes a default. */
export function formOf(x: Tagger): TaggerForm {
  const o = x.options;
  const p = o.program;
  return {
    name: x.name,
    method: x.method,
    model: x.model_id ?? "",
    words: o.words,
    own: o.own_words.join(", "),
    threshold: o.threshold === null ? "" : String(o.threshold),
    maxLabels: o.max_labels === null ? "" : String(o.max_labels),
    form: p?.form ?? "command",
    command: p?.form === "command" ? p.program : "",
    args: p?.form === "command" ? p.args.join("\n") : "{path}",
    url: p?.form === "endpoint" ? p.url : "",
    body: p?.form === "endpoint" ? (p.body ?? "") : "",
    timeLimit: o.time_limit === null ? "" : String(o.time_limit),
    closer: o.look_closer === true,
  };
}

/** The form after its method changes: the method's first model and that model's list. */
export function withMethod(form: TaggerForm, method: Method, models: readonly ModelInfo[]): TaggerForm {
  if (method === "local_program") return { ...form, method, model: "", words: null };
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
export type FormProblems = Partial<Record<"name" | "model" | "threshold" | "max_labels" | "program" | "time_limit", string>>;

/** Checks what the page can: a name, not one already in the list, a model, and the numbers. The rest is Owlbum's check. */
export function formProblems(form: TaggerForm, taggers: readonly Tagger[]): FormProblems {
  const out: FormProblems = {};
  const name = form.name.trim();
  if (name === "") out.name = t.add.needsName;
  else if (taggers.some((x) => x.name.toLowerCase() === name.toLowerCase())) out.name = t.add.nameTaken(name);
  if (form.method === "local_program") {
    if ((form.form === "command" ? form.command : form.url).trim() === "") {
      out.program = form.form === "command" ? t.program.needsCommand : t.program.needsUrl;
    }
    if (form.timeLimit.trim() !== "") {
      const n = Number(form.timeLimit);
      if (!(Number.isInteger(n) && n >= 1 && n <= 600)) out.time_limit = t.program.badTimeLimit;
    }
  } else if (form.model === "") out.model = t.add.needsModel;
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

/** A Local program's arguments: one per line, trimmed, without empty lines. */
export function argsOf(text: string): string[] {
  return text
    .split("\n")
    .map((a) => a.trim())
    .filter((a) => a !== "");
}

/** The program a Local program form runs. */
export function programOf(form: TaggerForm): Program {
  return form.form === "command"
    ? { form: "command", program: form.command.trim(), args: argsOf(form.args) }
    : { form: "endpoint", url: form.url.trim(), body: form.body.trim() === "" ? null : form.body };
}

/** The draft `tagging_tagger_add` takes. A blank number is null: the model's or method's default. */
export function draftOf(form: TaggerForm): TaggerDraft {
  const matching = form.method === "match_words";
  const describing = form.method === "describe";
  const local = form.method === "local_program";
  return {
    name: form.name.trim(),
    method: form.method,
    model_id: local || form.model === "" ? null : form.model,
    options: {
      words: matching ? form.words : null,
      own_words: matching && form.words === "own" ? ownWords(form.own) : [],
      threshold: describing || form.threshold.trim() === "" ? null : Number(form.threshold),
      max_labels: describing || form.maxLabels.trim() === "" ? null : Number(form.maxLabels),
      program: local ? programOf(form) : null,
      time_limit: local && form.timeLimit.trim() !== "" ? Number(form.timeLimit) : null,
      look_closer: form.method === "classify" && form.closer,
    },
  };
}

/** What a Local program tagger runs, in one line: the executable and its arguments, or the address. */
export function programLine(p: Program | null): string {
  if (p === null) return t.noModel;
  return p.form === "command" ? [p.program, ...p.args].join(" ") : p.url;
}

/** A tagger's draft with only its name changed (Rename). */
export function renamed(x: Tagger, name: string): TaggerDraft {
  return { name, method: x.method, model_id: x.model_id, options: x.options };
}

/** Whether a tagger can serve search by meaning: Match words on a model that keeps vectors. */
export function canMean(x: Tagger, models: readonly ModelInfo[]): boolean {
  return x.method === "match_words" && models.some((m) => m.id === x.model_id && m.makes_vectors);
}
