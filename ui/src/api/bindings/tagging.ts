// Generated from the Rust command registry (src-tauri/src/bindings.rs). Do not edit;
// run scripts/bindings.sh after changing a command, an event or a type.

import type { DownloadProgress } from "./DownloadProgress";
import type { HfSearch } from "./HfSearch";
import type { ModelInfo } from "./ModelInfo";
import type { ModelPreview } from "./ModelPreview";
import type { ModelsState } from "./ModelsState";
import type { PhotoTags } from "./PhotoTags";
import type { ProgramReply } from "./ProgramReply";
import type { RetryCleared } from "./RetryCleared";
import type { RuntimeDownloadProgress } from "./RuntimeDownloadProgress";
import type { TaggerDraft } from "./TaggerDraft";
import type { TaggerList } from "./TaggerList";
import type { TaggingProgress } from "./TaggingProgress";

export type TaggingCommands = {
  tagging_custom_add: { args: { repo: string; revision: string }; result: ModelInfo };
  tagging_custom_add_folder: { args: Record<string, never>; result: ModelInfo | null };
  tagging_download: { args: { model: string }; result: null };
  tagging_download_cancel: { args: Record<string, never>; result: null };
  tagging_focus: { args: { ids: Array<number> }; result: null };
  tagging_hf_search: { args: { query: string }; result: HfSearch };
  tagging_licence_open: { args: { licence: string; repo: string }; result: null };
  tagging_model_folder_add: { args: { folder: string; revision: string }; result: ModelInfo };
  tagging_model_folder_inspect: { args: Record<string, never>; result: ModelPreview | null };
  tagging_model_inspect: { args: { source: string }; result: ModelPreview };
  tagging_models: { args: Record<string, never>; result: ModelsState };
  tagging_pause: { args: { paused: boolean }; result: null };
  tagging_program_test: { args: { id: number; tagger: TaggerDraft }; result: ProgramReply };
  tagging_regenerate: { args: { id: number; tagger: string | null }; result: PhotoTags };
  tagging_remove: { args: { model: string }; result: null };
  tagging_rerun: { args: { id: number; tagger: string }; result: PhotoTags };
  tagging_restart: { args: Record<string, never>; result: null };
  tagging_retry_failed: { args: Record<string, never>; result: RetryCleared };
  tagging_runtime_download: { args: Record<string, never>; result: null };
  tagging_runtime_download_cancel: { args: Record<string, never>; result: null };
  tagging_start: { args: Record<string, never>; result: null };
  tagging_status: { args: Record<string, never>; result: TaggingProgress };
  tagging_tagger_add: { args: { tagger: TaggerDraft }; result: TaggerList };
  tagging_tagger_meaning: { args: { id: string | null }; result: TaggerList };
  tagging_tagger_move: { args: { id: string; to: number }; result: TaggerList };
  tagging_tagger_pause: { args: { id: string; paused: boolean }; result: TaggerList };
  tagging_tagger_remove: { args: { id: string }; result: TaggerList };
  tagging_tagger_update: { args: { id: string; tagger: TaggerDraft }; result: TaggerList };
  tagging_taggers: { args: Record<string, never>; result: TaggerList };
};

export type TaggingEvents = {
  download_progress: DownloadProgress;
  runtime_download_progress: RuntimeDownloadProgress;
  tagging_progress: TaggingProgress;
};
