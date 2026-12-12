// The models waiting to be downloaded (docs/07-tagging.md, "Settings →
// Photo tagging"; issue 329). Owlbum downloads one model at a time, and Set
// up recommended needs two, so the page keeps the rest and asks for the next
// when one ends. It lives outside the Settings dialog, so closing that does
// not stop it. Closing Owlbum does: the job then waits, with Download on it.

import { create } from "zustand";
import { api, toAppError } from "../../api";
import type { Api, Unlisten } from "../../api";
import { showTaggingBar } from "../album/tagging";
import { useAlbumStore } from "../album/session";

interface ModelQueue {
  /** The download this page asked for and that has not ended. */
  active: string | null;
  /** The models after it, in order. */
  waiting: string[];
  /** Why a model's last download failed, by model. */
  failed: Record<string, string>;
}

export const useModelQueue = create<ModelQueue>(() => ({ active: null, waiting: [], failed: {} }));

let stop: Unlisten | null = null;
let listenedTo: Api | null = null;

/** Follows the downloads: once per page load, or again when a test installs another backend. */
async function follow(): Promise<void> {
  if (listenedTo === api()) return;
  stop?.();
  stop = null;
  listenedTo = api();
  stop = await api().listen("download_progress", (p) => {
    if (!p.finished) return;
    const { active, failed } = useModelQueue.getState();
    useModelQueue.setState({
      active: active === p.model ? null : active,
      failed: p.error === null ? failed : { ...failed, [p.model]: p.error },
    });
    void next();
  });
}

/** Asks for the next download when none runs. */
async function next(): Promise<void> {
  const { active, waiting } = useModelQueue.getState();
  const model = waiting[0];
  if (active !== null || model === undefined) return;
  useModelQueue.setState({ active: model, waiting: waiting.slice(1) });
  try {
    await api().invoke("tagging_download", { model });
  } catch (e) {
    const error = toAppError(e);
    const now = useModelQueue.getState();
    if (error.code === "download_busy") {
      // Another download runs, which this page did not ask for: wait for its end.
      useModelQueue.setState({ active: null, waiting: [model, ...now.waiting] });
      return;
    }
    useModelQueue.setState({ active: null, failed: { ...now.failed, [model]: error.message } });
    await next();
  }
}

/** Downloads `models`, one after the other, after any that wait already. */
export async function downloadModels(models: readonly string[]): Promise<void> {
  if (models.length === 0) return;
  await follow();
  const { active, waiting, failed } = useModelQueue.getState();
  const fresh = [...new Set(models)].filter((m) => m !== active && !waiting.includes(m));
  const left = Object.fromEntries(Object.entries(failed).filter(([m]) => !fresh.includes(m)));
  useModelQueue.setState({ waiting: [...waiting, ...fresh], failed: left });
  await next();
}

/** Stops the running download, then goes on with those that wait. Owlbum sends no event for a cancelled one. */
export async function cancelDownload(): Promise<void> {
  await api().invoke("tagging_download_cancel");
  useModelQueue.setState({ active: null });
  void next();
}

/** Takes a model that has not started out of the queue. */
export function unqueue(model: string): void {
  useModelQueue.setState((s) => ({ waiting: s.waiting.filter((m) => m !== model) }));
}

/** For tests: nothing waits, and no backend is followed. */
export function resetModelQueue(): void {
  stop?.();
  stop = null;
  listenedTo = null;
  useModelQueue.setState({ active: null, waiting: [], failed: {} });
}

/**
 * Starts tagging the open album, as Start tagging does, and shows its bar
 * again if it was hidden, so tagging never runs out of sight. The flag holds
 * until the album closes, so a model that is still being downloaded is used
 * as soon as it is ready. Does nothing with no album, or a view-only one.
 */
export async function tagOpenAlbum(): Promise<void> {
  const status = useAlbumStore.getState().status;
  if (status === null || status.view_only !== null) return;
  await api().invoke("tagging_start");
  showTaggingBar(status.folder);
}
