import { onLeaveAlbum } from "../album/session";
// Regenerate's state (docs/07-tagging.md, "Regenerate"): the descriptions
// being written, by photo and tagger, kept while the section is folded,
// another photo is shown or the panel is closed, and the tags each reply
// brought back.

import { create } from "zustand";
import { api, toAppError } from "../../api";
import type { PhotoTags } from "../../api/bindings/PhotoTags";
import { showToast } from "../../controls";
import { useAlbumStore } from "../album";

export interface RegenerateState {
  /** A Regenerate running, as `{photo id}:{tagger id}`. */
  busy: string[];
  /** The tags a reply brought, with the detail revision they replace. */
  replies: Record<number, { tags: PhotoTags; revision: number }>;
}

export const useRegenerateStore = create<RegenerateState>(() => ({ busy: [], replies: {} }));

/** The key of one photo's Regenerate by one tagger. */
export const busyKey = (id: number, tagger: string) => `${id}:${tagger}`;

/** Which album is open: a reply for another album is dropped. */
const albumKey = () => {
  const s = useAlbumStore.getState().status;
  return s === null ? null : `${s.root}|${s.scope}`;
};

/**
 * Calls `tagging_regenerate(id, tagger)` unless one already runs for that
 * photo and tagger. `revision` is that of the detail shown, which the reply
 * replaces until a newer detail arrives.
 */
export async function regenerate(id: number, revision: number, tagger: string, full = false): Promise<PhotoTags | null> {
  const key = busyKey(id, tagger);
  if (useRegenerateStore.getState().busy.includes(key)) return null;
  useRegenerateStore.setState((s) => ({ busy: [...s.busy, key] }));
  const album = albumKey();
  try {
    const tags = await api().invoke(full ? "tagging_rerun" : "tagging_regenerate", { id, tagger });
    if (albumKey() !== album) return null;
    useRegenerateStore.setState((s) => ({ replies: { ...s.replies, [id]: { tags, revision } } }));
    return tags;
  } catch (e) {
    if (albumKey() === album) showToast({ kind: "error", message: toAppError(e).message });
    return null;
  } finally {
    useRegenerateStore.setState((s) => ({ busy: s.busy.filter((b) => b !== key) }));
  }
}

/** Forgets everything. For tests. */
export function resetRegenerate(): void {
  useRegenerateStore.setState({ busy: [], replies: {} });
}

onLeaveAlbum(async () => { useRegenerateStore.setState({ replies: {} }); });
