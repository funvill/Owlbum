// Generated from the Rust command registry (src-tauri/src/bindings.rs). Do not edit;
// run scripts/bindings.sh after changing a command, an event or a type.

import type { CopiedFiles } from "./CopiedFiles";
import type { CopiedImage } from "./CopiedImage";
import type { CopiedPaths } from "./CopiedPaths";
import type { CopiesCheck } from "./CopiesCheck";
import type { CopiesProgress } from "./CopiesProgress";
import type { CopyOptions } from "./CopyOptions";
import type { CopyPreset } from "./CopyPreset";
import type { Dragged } from "./Dragged";
import type { SavedCopies } from "./SavedCopies";
import type { SavedFrame } from "./SavedFrame";
import type { TrashQuestion } from "./TrashQuestion";
import type { Trashed } from "./Trashed";

export type FileCommands = {
  file_copies_cancel: { args: Record<string, never>; result: null };
  file_copies_check: { args: { photo_ids: Array<number>; options: CopyOptions }; result: CopiesCheck };
  file_copies_pick_folder: { args: { start: string | null }; result: string | null };
  file_copies_reveal: { args: Record<string, never>; result: null };
  file_copy_files: { args: { photo_ids: Array<number> }; result: CopiedFiles };
  file_copy_image: { args: { photo_id: number }; result: CopiedImage };
  file_copy_paths: { args: { photo_ids: Array<number> }; result: CopiedPaths };
  file_copy_preset_read: { args: Record<string, never>; result: CopyPreset | null };
  file_copy_preset_write: { args: { preset: CopyPreset }; result: string | null };
  file_copy_presets: { args: Record<string, never>; result: Array<CopyPreset> };
  file_copy_text: { args: { content: string }; result: null };
  file_prepare_drag: { args: { photo_ids: Array<number> }; result: null };
  file_reveal: { args: { photo_id: number }; result: null };
  file_save_copies: { args: { photo_ids: Array<number>; options: CopyOptions }; result: SavedCopies };
  file_save_frame: { args: { photo_id: number; at_ms: number }; result: SavedFrame };
  file_start_drag: { args: { photo_ids: Array<number> }; result: Dragged };
  file_trash: { args: { ticket: number }; result: Trashed };
  file_trash_ask: { args: { photo_ids: Array<number> }; result: TrashQuestion | null };
};

export type FileEvents = {
  file_copies_progress: CopiesProgress;
};
