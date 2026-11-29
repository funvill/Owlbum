import { useState } from "react";
import { create } from "zustand";
import { api, toAppError } from "../../api";
import type { CopiesProgress } from "../../api/bindings/CopiesProgress";
import type { CopyOptions } from "../../api/bindings/CopyOptions";
import type { SavedCopies } from "../../api/bindings/SavedCopies";
import { Button, Checkbox, Dialog, ProgressBar, RadioGroup, SelectField, TextField } from "../../controls";
import { showToast } from "../../controls/toastQueue";
import { copiesText as t } from "../../text/copies";
import { useSettingsStore } from "../app/settings";

// The photo menu's Save as… (docs/06-editing-and-file-actions.md, "Save
// copies"; owner's feedback, issue 238): a dialog of choices, remembered
// as the setting `save_copies`, then a job in Rust with a bar under the top
// bar and a toast at the end.

interface Asking {
  ids: number[];
  /** The file name of the one photo, for the title. */
  name: string;
}

interface CopiesState {
  /** The photos the open dialog is for; null when it is closed. */
  asking: Asking | null;
  /** The photos of the running job; null when none runs. */
  running: number[] | null;
  progress: CopiesProgress | null;
}

const idle: CopiesState = { asking: null, running: null, progress: null };

export const useCopiesStore = create<CopiesState>(() => idle);

/** For tests: closes the dialog and forgets any job. */
export function resetCopies(): void {
  useCopiesStore.setState(idle, true);
}

/** Opens the Save as… dialog for the photos `ids`; `name` is the first one's file name. */
export function openSaveCopies(ids: readonly number[], name: string): void {
  useCopiesStore.setState({ asking: { ids: [...ids], name } });
}

/** Whether copies are being saved now. */
export function savingCopies(): boolean {
  return useCopiesStore.getState().running !== null;
}

/** The choices before any was remembered: as Rust's `CopyOptions::default`. */
export const COPY_DEFAULTS: CopyOptions = {
  folder: null,
  mode: "original",
  edits: true,
  resize: false,
  long_edge: 2048,
  limit: false,
  max_mb: 20,
  format: "keep",
  quality: 90,
  metadata: "keep",
};

/** The ranges Rust checks (`files::copies`). */
const RANGES = { long_edge: [16, 100_000], max_mb: [1, 10_000], quality: [50, 100] } as const;

type NumberKey = keyof typeof RANGES;

/** A field's text as its whole number, or null when it is not one in range. */
function numberIn(text: string, key: NumberKey): number | null {
  const [lo, hi] = RANGES[key];
  if (!/^\d+$/.test(text.trim())) return null;
  const n = Number(text.trim());
  return n >= lo && n <= hi ? n : null;
}

/** The toast at the end of a job: counts, skipped, failed (up to three names) and Show in folder. */
export function copiesToast(out: SavedCopies): void {
  let message = t.saved(out.saved);
  if (out.skipped > 0) message += t.skipped(out.skipped);
  if (out.failed.length > 0) {
    const names = out.failed.slice(0, 3).map((f) => f.name);
    message += t.failed(out.failed.length, names.join(", ") + (out.failed.length > 3 ? "…" : ""));
  }
  if (out.cancelled) message += t.cancelled;
  const only = out.failed.length === 1 && out.saved === 0 && out.skipped === 0 ? out.failed[0] : undefined;
  showToast({
    kind: out.failed.length > 0 ? "error" : "info",
    message: only?.message ?? message,
    action:
      out.saved > 0
        ? {
            label: t.show,
            onAction: () => {
              api()
                .invoke("file_copies_reveal")
                .catch((e: unknown) => showToast({ kind: "error", message: toAppError(e).message }));
            },
          }
        : undefined,
  });
}

/** Runs the job: progress from `file_copies_progress`, a toast at the end. */
export async function saveCopies(ids: readonly number[], options: CopyOptions): Promise<void> {
  if (savingCopies()) return;
  useCopiesStore.setState({ running: [...ids], progress: null });
  const stop = await api().listen("file_copies_progress", (progress) => useCopiesStore.setState({ progress }));
  try {
    copiesToast(await api().invoke("file_save_copies", { photo_ids: [...ids], options }));
  } catch (e) {
    showToast({ kind: "error", message: toAppError(e).message });
  } finally {
    stop();
    useCopiesStore.setState({ running: null, progress: null });
  }
}

/** The Save as… dialog, shown while `asking` is set. */
export function SaveCopiesDialog() {
  const asking = useCopiesStore((s) => s.asking);
  if (asking === null) return null;
  return <CopiesForm asking={asking} />;
}

function close(): void {
  useCopiesStore.setState({ asking: null });
}

function CopiesForm({ asking }: { asking: Asking }) {
  const remembered = useSettingsStore((s) => s.settings?.save_copies) ?? COPY_DEFAULTS;
  const [o, setO] = useState<CopyOptions>(() => ({ ...COPY_DEFAULTS, ...remembered }));
  const [numbers, setNumbers] = useState<Record<NumberKey, string>>(() => ({
    long_edge: String(o.long_edge),
    max_mb: String(o.max_mb),
    quality: String(o.quality),
  }));
  const set = (patch: Partial<CopyOptions>) => setO((now) => ({ ...now, ...patch }));
  const changed = o.mode === "changed";
  const used: Record<NumberKey, boolean> = {
    long_edge: changed && o.resize,
    max_mb: changed && o.limit,
    quality: changed,
  };
  const errorOf = (key: NumberKey): string | undefined =>
    used[key] && numberIn(numbers[key], key) === null ? t.outOfRange(RANGES[key][0], RANGES[key][1]) : undefined;
  const firstError = (Object.keys(RANGES) as NumberKey[]).map(errorOf).find((e) => e !== undefined);
  const blocked = o.folder === null ? t.chooseFolderFirst : firstError;

  const choose = async () => {
    try {
      const folder = await api().invoke("file_copies_pick_folder", { start: o.folder });
      if (folder !== null) set({ folder });
    } catch (e) {
      showToast({ kind: "error", message: toAppError(e).message });
    }
  };

  const save = () => {
    const options: CopyOptions = {
      ...o,
      long_edge: numberIn(numbers.long_edge, "long_edge") ?? o.long_edge,
      max_mb: numberIn(numbers.max_mb, "max_mb") ?? o.max_mb,
      quality: numberIn(numbers.quality, "quality") ?? o.quality,
    };
    close();
    void useSettingsStore
      .getState()
      .update({ save_copies: options })
      .catch(() => {});
    void saveCopies(asking.ids, options);
  };

  const numberField = (key: NumberKey, label: string) => (
    <TextField
      label={label}
      type="number"
      inputMode="numeric"
      min={RANGES[key][0]}
      max={RANGES[key][1]}
      value={numbers[key]}
      error={errorOf(key)}
      onChange={(v) => setNumbers((n) => ({ ...n, [key]: v }))}
    />
  );

  return (
    <Dialog
      open
      title={asking.ids.length === 1 ? t.titleOne(asking.name) : t.titleMany(asking.ids.length)}
      onClose={close}
      actions={
        <>
          <Button onClick={close}>{t.cancel}</Button>
          <Button kind="primary" disabledReason={blocked} onClick={save}>
            {t.save}
          </Button>
        </>
      }
    >
      <div className="ow-field">
        <span className="ow-field__label">{t.folder}</span>
        <p data-testid="copies-folder">{o.folder ?? t.noFolder}</p>
        <Button size="sm" icon="folder" onClick={() => void choose()}>
          {t.choose}
        </Button>
      </div>
      <RadioGroup
        label={t.what}
        value={o.mode}
        onChange={(v) => set({ mode: v === "changed" ? "changed" : "original" })}
        options={[
          { value: "original", label: t.original, description: t.originalHelp },
          { value: "changed", label: t.changed, description: t.changedHelp },
        ]}
      />
      {changed && (
        <>
          <Checkbox label={t.edits} description={t.editsHelp} checked={o.edits} onChange={(edits) => set({ edits })} />
          <Checkbox label={t.resize} checked={o.resize} onChange={(resize) => set({ resize })} />
          {o.resize && numberField("long_edge", t.longEdge)}
          <Checkbox
            label={t.limit}
            description={t.limitHelp}
            checked={o.limit}
            onChange={(limit) => set({ limit })}
          />
          {o.limit && numberField("max_mb", t.maxMb)}
          <SelectField
            label={t.format}
            value={o.format}
            onChange={(v) => set({ format: v === "jpeg" ? "jpeg" : "keep" })}
            options={[
              { value: "keep", label: t.formatKeep },
              { value: "jpeg", label: t.formatJpeg },
            ]}
          />
          {numberField("quality", t.quality)}
          <RadioGroup
            label={t.metadata}
            value={o.metadata}
            onChange={(v) => set({ metadata: v === "no_location" || v === "none" ? v : "keep" })}
            options={[
              { value: "keep", label: t.metadataKeep },
              { value: "no_location", label: t.metadataNoLocation },
              { value: "none", label: t.metadataNone },
            ]}
          />
        </>
      )}
    </Dialog>
  );
}

/**
 * The line under the top bar while copies are saved: how far the job is,
 * and Cancel, which stops it after the photo being copied. It uses the
 * tagging bar's look.
 */
export function CopiesBar() {
  const running = useCopiesStore((s) => s.running);
  const progress = useCopiesStore((s) => s.progress);
  if (running === null) return null;
  const total = progress?.total ?? running.length;
  const done = progress?.done ?? 0;
  return (
    <div className="ow-tagging-bar" role="region" aria-label={t.barRegion}>
      <div className="ow-tagging-bar__progress">
        <ProgressBar label={t.saving(done, total)} value={done} max={total} />
      </div>
      <Button
        size="sm"
        onClick={() => {
          api()
            .invoke("file_copies_cancel")
            .catch(() => {});
        }}
      >
        {t.stop}
      </Button>
    </div>
  );
}
