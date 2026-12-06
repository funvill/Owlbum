import type { CopyPreset } from "../bindings/CopyPreset";
import type { FileCommands } from "../bindings/file";
import type { AreaHandlers } from "./types";

/** The most photos copy files, copy path and dragging act on, as Rust's `files::LIMIT`. */
export const FILE_LIMIT = 500;

const unique = (ids: number[]) => [...new Set(ids)];

let asked: number[] = [];

/**
 * The fake backend's `file_` commands. Every id is taken to be a photo
 * whose file exists, and the confirm is always accepted. Nothing is kept:
 * a test that needs the result to change replaces these and emits
 * `album_changed` itself.
 */
/** The built-in export preset, as Rust's `presets::built_in`. */
export function fakeWebsitePreset(): CopyPreset {
  return {
    name: "Website gallery",
    options: {
      folder: null,
      preset: null,
      mode: "changed",
      edits: true,
      resize: true,
      long_edge: 2560,
      limit: true,
      max_mb: 3,
      format: "webp",
      quality: 85,
      lossless: false,
      srgb: true,
      names: "title",
      metadata: "keep",
      private: true,
      album: { typed: true, star: false, place: true, people: false, keywords: false, description: true },
      sidecar: false,
      manifest: true,
      need_keywords: [],
      check: true,
    },
  };
}

export const fileHandlers: AreaHandlers<FileCommands> = {
  file_copies_cancel: () => null,
  // The picker was cancelled. A test that picks a folder replaces this.
  file_copies_pick_folder: () => null,
  file_copies_reveal: () => null,
  file_copy_presets: () => [fakeWebsitePreset()],
  // Nothing to fix. A test of the check replaces this.
  file_copies_check: () => ({ no_keyword: [], no_date: [], small: [], parts: [] }),
  // The file dialogs were cancelled. A test that picks a file replaces these.
  file_copy_preset_read: () => null,
  file_copy_preset_write: () => null,
  file_save_copies: ({ photo_ids }) => ({ saved: unique(photo_ids).length, skipped: 0, failed: [], cancelled: false }),
  file_copy_files: ({ photo_ids }) => {
    const ids = unique(photo_ids);
    return {
      copied: Math.min(ids.length, FILE_LIMIT),
      dropped: Math.max(0, ids.length - FILE_LIMIT),
      as: "files",
      with_edits: false,
    };
  },
  file_copy_image: () => ({ scaled: false, file: false }),
  file_copy_text: () => null,
  file_copy_paths: ({ photo_ids }) => {
    const ids = unique(photo_ids);
    return { copied: Math.min(ids.length, FILE_LIMIT), dropped: Math.max(0, ids.length - FILE_LIMIT) };
  },
  file_prepare_drag: () => null,
  file_reveal: () => null,
  file_save_frame: ({ photo_id, at_ms }) => {
    const s = Math.floor(at_ms / 1000);
    const two = (n: number) => String(n).padStart(2, "0");
    return { name: `video-${photo_id}_${two(Math.floor(s / 3600))}-${two(Math.floor(s / 60) % 60)}-${two(s % 60)}.jpg` };
  },
  file_start_drag: ({ photo_ids }) => ({ dragged: Math.min(unique(photo_ids).length, FILE_LIMIT), with_edits: false }),
  file_trash_ask: ({ photo_ids }) => {
    asked = unique(photo_ids);
    const n = asked.length;
    if (n === 0) return null;
    return {
      ticket: asked[0]!,
      count: n,
      message: n === 1 ? `Move "p${asked[0]}.jpg" to the Recycle Bin?` : `Move ${n} photos to the Recycle Bin?`,
      detail: `You can restore ${n === 1 ? "it" : "them"} from the Recycle Bin.`,
      button: "Move to Recycle Bin",
    };
  },
  file_trash: ({ ticket }) => {
    const ids = asked[0] === ticket ? asked : [];
    asked = [];
    return { trashed: ids, failed: [], cancelled: ids.length === 0, revision: 0 };
  },
};
