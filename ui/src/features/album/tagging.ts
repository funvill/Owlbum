// The page's view of tagging: the newest `tagging_progress`, read once with
// `tagging_status` and then from the event alone (docs/07-tagging.md, "Status
// and the `tagging_progress` event"). The page never polls.

import { create } from "zustand";
import { api, toAppError } from "../../api";
import type { Api, Unlisten } from "../../api";
import type { ModelsState } from "../../api/bindings/ModelsState";
import type { RuntimeDownloadProgress } from "../../api/bindings/RuntimeDownloadProgress";
import type { TaggingProgress } from "../../api/bindings/TaggingProgress";
import { showToast } from "../../controls";

export interface TaggingState {
  /** The newest status; null until the first arrives. */
  progress: TaggingProgress | null;
  /** The finished-with-failures line was closed while the counts were these. */
  hiddenAt: string | null;
  /**
   * The models' names by kind of job (the first working tagger of each), read
   * with `tagging_models` when a run starts; for the bar's tooltip.
   */
  models: { describe: string | null; keywords: string | null; species?: string | null } | null;
  /** When this run, or its step, was first seen running, and how many were seen then: the time left is worked out from it. */
  since: { at: number; seen: number } | null;
  /**
   * Downloading ONNX Runtime after the user asked (docs/07-tagging.md,
   * "Downloading the runtime"): the bytes so far, or why it failed.
   */
  runtime: { received: number; total: number } | null;
  runtimeError: string | null;
  /**
   * The opened folders whose tagging bar was dismissed: it stays hidden for
   * them until Owlbum is started again (owner's feedback on 0.2.4, issue 299).
   */
  dismissed: string[];
}

const empty = {
  progress: null,
  hiddenAt: null,
  models: null,
  since: null,
  runtime: null,
  runtimeError: null,
  dismissed: [],
};

export const useTaggingStore = create<TaggingState>(() => ({ ...empty }));

/** The clock the time left is measured with; tests replace it. */
let now = () => Date.now();

/** For tests: the clock the time left is measured with. */
export function setTaggingClock(clock: () => number): void {
  now = clock;
}

/**
 * The model labels of the first running tagger of each kind: describing,
 * keywords (a Match words tagger with a list other than species), and
 * species (Classify, or the species list). The tagger list view is issue 284.
 */
export function modelsByKind(state: ModelsState): NonNullable<TaggingState["models"]> {
  const running = state.taggers.taggers.filter((t) => !t.paused && !state.not_working.includes(t.id));
  const model = (id: string | null) => state.models.find((m) => m.id === id);
  const kind = (t: (typeof running)[number]) => {
    if (t.method === "describe") return "describe";
    const words = t.options.words ?? model(t.model_id)?.words ?? null;
    return t.method === "classify" || words === "species" ? "species" : "keywords";
  };
  const label = (k: string) => {
    const t = running.find((x) => kind(x) === k);
    return t === undefined ? null : (model(t.model_id)?.label ?? null);
  };
  return { describe: label("describe"), keywords: label("keywords"), species: label("species") };
}

/** Reads the running models' names for the bar's tooltip (issue 198). A failure leaves them unknown. */
async function readModels(): Promise<void> {
  try {
    const state = await api().invoke("tagging_models");
    useTaggingStore.setState({ models: modelsByKind(state) });
  } catch {
    // The tooltip says what tagging does without the models' names.
  }
}

/**
 * How far the work at hand is: the step's own count when there is more than
 * one step (issue 329), since no photo is done until the last one; else the
 * photos done and failed.
 */
export function workDone(p: TaggingProgress): { seen: number; total: number } {
  return p.step === null ? { seen: p.done + p.failed, total: p.total } : { seen: p.step.done, total: p.step.total };
}

/** True when `p` is timed apart from `before`: another step, or a word list whose first count says how much an earlier run had read. */
function anotherStep(p: TaggingProgress, before: TaggingProgress | null): boolean {
  const a = before?.step ?? null;
  const b = p.step;
  if (a === null || b === null) return a !== b;
  return a.number !== b.number || a.preparing !== b.preparing || (b.preparing && a.done === 0 && b.done > 0);
}

/** A new status: a run or a step that starts is timed from here; a run's models are read. */
function arrived(p: TaggingProgress): void {
  const before = useTaggingStore.getState();
  const starts = p.running && (before.since === null || !(before.progress?.running ?? false));
  const timed = starts || anotherStep(p, before.progress);
  useTaggingStore.setState({
    progress: p,
    since: !p.running ? null : timed ? { at: now(), seen: workDone(p).seen } : before.since,
  });
  if (starts) void readModels();
}

/**
 * The seconds the run, or its step, still needs, from the pace since it started:
 * none until 3 photos and 10 seconds have gone by.
 */
export function secondsLeft(p: TaggingProgress, since: TaggingState["since"], at = now()): number | null {
  if (since === null || !p.running) return null;
  const { seen, total } = workDone(p);
  const did = seen - since.seen;
  const took = (at - since.at) / 1000;
  if (did < 3 || took < 10) return null;
  return Math.max(0, ((total - seen) * took) / did);
}

/** The counts as one string: closing the line hides it until this changes. */
export function countsKey(p: TaggingProgress): string {
  return `${p.total}|${p.done}|${p.failed}`;
}

/** The runtime download moved on, finished or failed. */
function runtimeArrived(e: RuntimeDownloadProgress): void {
  if (e.finished) useTaggingStore.setState({ runtime: null, runtimeError: e.error });
  else useTaggingStore.setState({ runtime: { received: e.received, total: e.total }, runtimeError: null });
}

/** Downloads the missing runtime: the user asked, from the tagging bar. */
export async function downloadRuntime(): Promise<void> {
  useTaggingStore.setState({ runtime: { received: 0, total: 0 }, runtimeError: null });
  try {
    await api().invoke("tagging_runtime_download");
  } catch (e) {
    useTaggingStore.setState({ runtime: null, runtimeError: toAppError(e).message });
  }
}

/** Stops the runtime download. */
export async function cancelRuntimeDownload(): Promise<void> {
  await taggingAction(() => api().invoke("tagging_runtime_download_cancel"));
  useTaggingStore.setState({ runtime: null, runtimeError: null });
}

let listening: Unlisten | null = null;
let listeningRuntime: Unlisten | null = null;
/** The backend listened to: once per page load, or again when a test installs another. */
let listenedTo: Api | null = null;

/** Listens for `tagging_progress`, then reads `tagging_status`. Once per page load. */
export async function startTagging(): Promise<void> {
  if (listenedTo === api()) return;
  listening?.();
  listening = null;
  listeningRuntime?.();
  listeningRuntime = null;
  listenedTo = api();
  try {
    listening = await api().listen("tagging_progress", arrived);
    listeningRuntime = await api().listen("runtime_download_progress", runtimeArrived);
    const status = await api().invoke("tagging_status");
    // An event that arrived meanwhile is newer.
    if (useTaggingStore.getState().progress === null) arrived(status);
  } catch {
    // No status: the bar stays hidden until the first event.
  }
}

/** Stops listening and forgets the status. For tests. */
export function resetTagging(): void {
  listening?.();
  listening = null;
  listeningRuntime?.();
  listeningRuntime = null;
  listenedTo = null;
  useTaggingStore.setState({ ...empty });
  now = () => Date.now();
}

/** Closes the "could not be tagged" line until the counts next change. */
export function hideTaggingLine(): void {
  const p = useTaggingStore.getState().progress;
  if (p !== null) useTaggingStore.setState({ hiddenAt: countsKey(p) });
}

/**
 * Hides the tagging bar for the opened folder `folder` until Owlbum is
 * started again. Tagging that runs or waits to run is paused, so nothing
 * goes on out of sight (issue 299).
 */
export async function dismissTaggingBar(folder: string): Promise<void> {
  const { dismissed, progress } = useTaggingStore.getState();
  if (!dismissed.includes(folder)) useTaggingStore.setState({ dismissed: [...dismissed, folder] });
  if (progress !== null && progress.started && !progress.paused) {
    await taggingAction(() => api().invoke("tagging_pause", { paused: true }));
  }
}

/** Shows the tagging bar of `folder` again: tagging was started from Settings (issue 329). */
export function showTaggingBar(folder: string): void {
  useTaggingStore.setState((s) => ({ dismissed: s.dismissed.filter((f) => f !== folder) }));
}

/** Runs one of the bar's commands; an error raises a toast. The page waits for the next event. */
export async function taggingAction(run: () => Promise<unknown>): Promise<void> {
  try {
    await run();
  } catch (e) {
    showToast({ kind: "error", message: toAppError(e).message });
  }
}
