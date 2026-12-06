import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { create } from "zustand";
import { api, toAppError } from "../../api";
import type { CopiesCheck } from "../../api/bindings/CopiesCheck";
import type { CopiesProgress } from "../../api/bindings/CopiesProgress";
import type { CopyOptions } from "../../api/bindings/CopyOptions";
import type { CopyPreset } from "../../api/bindings/CopyPreset";
import type { SavedCopies } from "../../api/bindings/SavedCopies";
import {
  Button,
  Checkbox,
  Dialog,
  MenuButton,
  ProgressBar,
  RadioGroup,
  SelectField,
  TextField,
  type MenuEntry,
} from "../../controls";
import { showToast } from "../../controls/toastQueue";
import { copiesText as t } from "../../text/copies";
import { useSettingsStore } from "../app/settings";
import "./SaveCopies.css";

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
  preset: null,
  mode: "original",
  edits: true,
  resize: false,
  long_edge: 2048,
  limit: false,
  max_mb: 20,
  format: "keep",
  quality: 90,
  lossless: true,
  srgb: false,
  names: "original",
  metadata: "keep",
  private: false,
  album: { typed: true, star: true, place: true, people: true, keywords: true, description: true },
  sidecar: false,
  manifest: false,
  need_keywords: [],
  check: false,
};

/** The most keywords a photo can be asked for, and the longest one: Rust's `NEED_MAX` and `NEED_CHARS`. */
const NEED_MAX = 50;
const NEED_CHARS = 60;

/** The keywords typed in one line, separated by commas. */
function keywordsOf(text: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const part of text.split(",")) {
    const word = part.trim().replace(/\s+/g, " ").slice(0, NEED_CHARS).trim();
    const key = word.toLowerCase();
    if (word === "" || seen.has(key)) continue;
    seen.add(key);
    out.push(word);
  }
  return out.slice(0, NEED_MAX);
}

/** How many names of each list the check before saving shows. */
const FOUND_SHOWN = 20;

/** The album info checkboxes, in the dialog's order. */
const ALBUM_PARTS = ["typed", "star", "place", "people", "keywords", "description"] as const;

/** The most presets of your own and the longest name (Rust checks the same, `files::presets`). */
export const MAX_COPY_PRESETS = 100;
export const MAX_PRESET_NAME_CHARS = 60;

/** `o` as a preset holds it: no folder, and no preset of its own. */
function presetOptions(o: CopyOptions): CopyOptions {
  return { ...o, folder: null, preset: null };
}

/** `name`, or `name (2)` and so on, so that it is none of `taken` (ignoring case). */
export function freePresetName(name: string, taken: readonly string[]): string {
  const used = (n: string) => taken.some((t) => t.toLowerCase() === n.toLowerCase());
  if (!used(name)) return name;
  for (let n = 2; ; n += 1) {
    const tail = ` (${n})`;
    const next = name.slice(0, MAX_PRESET_NAME_CHARS - tail.length).trimEnd() + tail;
    if (!used(next)) return next;
  }
}

/**
 * True when a copy made by `o` carries album info: as Rust's
 * `CopyOptions::album_info`, an exact copy carries it only in a sidecar,
 * and "Remove location only" leaves the place out.
 */
export function carriesAlbumInfo(o: CopyOptions): boolean {
  if (o.mode === "original" && !o.sidecar) return false;
  return ALBUM_PARTS.some((part) => o.album[part] && !(part === "place" && o.mode !== "original" && o.metadata === "no_location"));
}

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

type Format = CopyOptions["format"];
const FORMATS: readonly Format[] = ["keep", "jpeg", "png", "webp", "tiff"];
const isFormat = (v: string): v is Format => (FORMATS as readonly string[]).includes(v);

/** Whether a JPEG can be written: JPEG chosen, or the photo's own format in changed copies. */
function jpegCan(o: CopyOptions): boolean {
  return o.format === "jpeg" || (o.format === "keep" && o.mode === "changed");
}

/** Whether the Quality number is used: a JPEG can be written, or a lossy WebP is. */
function qualityUsed(o: CopyOptions): boolean {
  return jpegCan(o) || (o.format === "webp" && !o.lossless);
}

/** The line above the buttons: what Save will write (issue 279). */
export function copiesSummary(o: CopyOptions, count: number): string {
  const sidecars = o.sidecar && carriesAlbumInfo(o);
  if (o.mode === "original")
    return (
      t.summaryOriginal(count) +
      (o.names === "title" ? `, ${t.summaryTitleNames}` : "") +
      (sidecars ? `, ${t.summarySidecars}` : "")
    );
  const parts: string[] = [];
  if (!o.edits) parts.push(t.summaryNoEdits);
  if (o.resize) parts.push(t.summaryLongEdge(o.long_edge));
  if (o.limit) parts.push(t.summaryUnder(o.max_mb));
  if (o.metadata === "no_location") parts.push(t.summaryNoLocation);
  if (o.metadata === "none") parts.push(t.summaryNoMetadata);
  if (o.private && o.metadata !== "none") parts.push(t.summaryPrivate);
  if (o.srgb) parts.push(t.summarySrgb);
  if (o.names === "title") parts.push(t.summaryTitleNames);
  parts.push(carriesAlbumInfo(o) ? t.summaryAlbumInfo : t.summaryNoAlbumInfo);
  if (sidecars) parts.push(t.summarySidecars);
  const format =
    o.format === "keep"
      ? t.summaryOwnFormat
      : o.format === "webp" && !o.lossless
        ? t.summaryLossy(o.quality)
        : o.format === "jpeg"
          ? t.summaryQuality(o.quality)
          : t.formats[o.format];
  return t.summaryChanged(count, format, parts);
}

interface SectionProps {
  title: string;
  /** The line under the heading. */
  note?: string | undefined;
  /** Why the section does not apply; it is greyed out and skipped by Tab. */
  disabledReason?: string | undefined;
  children: ReactNode;
}

/** A section of the dialog: a heading, a line under it, and its controls. */
function Section({ title, note, disabledReason, children }: SectionProps) {
  const noteId = useId();
  const line = disabledReason ?? note;
  return (
    <fieldset
      className="ow-copies__section"
      disabled={disabledReason !== undefined}
      aria-describedby={line !== undefined ? noteId : undefined}
    >
      <legend className="ow-copies__heading">{title}</legend>
      {line !== undefined && (
        <p id={noteId} className="ow-copies__note">
          {line}
        </p>
      )}
      {children}
    </fieldset>
  );
}

function CopiesForm({ asking }: { asking: Asking }) {
  const remembered = useSettingsStore((s) => s.settings?.save_copies) ?? COPY_DEFAULTS;
  // Original files are written in their own format, whatever was remembered.
  const [o, setO] = useState<CopyOptions>(() => {
    const start = { ...COPY_DEFAULTS, ...remembered, album: { ...COPY_DEFAULTS.album, ...remembered.album } };
    return start.mode === "original" ? { ...start, format: "keep" } : start;
  });
  const [numbers, setNumbers] = useState<Record<NumberKey, string>>(() => ({
    long_edge: String(o.long_edge),
    max_mb: String(o.max_mb),
    quality: String(o.quality),
  }));
  // The keywords as typed; `o.need_keywords` is the list they make.
  const [need, setNeed] = useState(() => o.need_keywords.join(", "));
  // What the check before saving found, while it is shown (issue 315).
  const [found, setFound] = useState<CopiesCheck | null>(null);
  const [checking, setChecking] = useState(false);
  // Once a choice changes, a click beside the dialog no longer drops it.
  const [dirty, setDirty] = useState(false);
  const summaryId = useId();
  // The preset last picked; `o.preset` names it only until a choice changes.
  const [base, setBase] = useState<string | null>(o.preset);
  const set = (patch: Partial<CopyOptions>) => {
    setDirty(true);
    // The folder is not part of a preset, so choosing one keeps it.
    const keeps = Object.keys(patch).every((k) => k === "folder");
    setO((now) => ({ ...now, ...patch, preset: keeps ? now.preset : null }));
  };
  const applyPreset = (p: CopyPreset, folder: string | null, picked = true) => {
    if (picked) setDirty(true);
    // No name: the choices stay and belong to no preset (one was deleted).
    const name = p.name === "" ? null : p.name;
    setBase(name);
    setO((now) => ({ ...COPY_DEFAULTS, ...p.options, folder: folder ?? now.folder, preset: name }));
    setNeed((p.options.need_keywords ?? []).join(", "));
    setNumbers({
      long_edge: String(p.options.long_edge),
      max_mb: String(p.options.max_mb),
      quality: String(p.options.quality),
    });
  };
  const setNumber = (key: NumberKey, v: string) => {
    setDirty(true);
    setNumbers((n) => ({ ...n, [key]: v }));
    setO((now) => (now.preset === null ? now : { ...now, preset: null }));
  };
  // The dialog opens on a preset's current choices, not the ones remembered
  // with its name: a built-in preset changes between versions (a choice
  // remembered by 0.2.12 kept the keywords 0.2.13 leaves out). The folder
  // shown stays.
  const freshPreset = (p: CopyPreset) => applyPreset(p, null, false);
  // The remembered preset was deleted or renamed since: the choices stay.
  const presetGone = () => {
    setBase(null);
    setO((now) => (now.preset === null ? now : { ...now, preset: null }));
  };
  const changed = o.mode === "changed";
  const withQuality = qualityUsed(o);
  const used: Record<NumberKey, boolean> = {
    long_edge: changed && o.resize,
    max_mb: changed && o.limit,
    quality: changed && withQuality,
  };
  const labels: Record<NumberKey, string> = { long_edge: t.longEdge, max_mb: t.maxMb, quality: t.quality };
  const bad = (key: NumberKey) => used[key] && numberIn(numbers[key], key) === null;
  const errorOf = (key: NumberKey): string | undefined =>
    bad(key) ? t.outOfRange(RANGES[key][0], RANGES[key][1]) : undefined;
  const firstBad = (Object.keys(RANGES) as NumberKey[]).find(bad);
  const blocked =
    o.folder === null
      ? t.chooseFolderFirst
      : firstBad !== undefined
        ? t.fieldOutOfRange(labels[firstBad], RANGES[firstBad][0], RANGES[firstBad][1])
        : undefined;
  const options: CopyOptions = {
    ...o,
    long_edge: numberIn(numbers.long_edge, "long_edge") ?? o.long_edge,
    max_mb: numberIn(numbers.max_mb, "max_mb") ?? o.max_mb,
    quality: numberIn(numbers.quality, "quality") ?? o.quality,
  };
  const onlyChanged = changed ? undefined : t.onlyChanged;

  const choose = async () => {
    try {
      const folder = await api().invoke("file_copies_pick_folder", { start: o.folder });
      if (folder !== null) set({ folder });
    } catch (e) {
      showToast({ kind: "error", message: toAppError(e).message });
    }
  };

  // Save asks for the check first when the choices want one; with nothing
  // found the copies are saved as before.
  const save = () => {
    const wanted = options.mode === "changed" && (options.check || options.need_keywords.length > 0);
    if (!wanted) return go();
    if (checking) return;
    setChecking(true);
    api()
      .invoke("file_copies_check", { photo_ids: [...asking.ids], options })
      .then((check) => {
        const clear =
          check.no_keyword.length + check.no_date.length + check.small.length + check.parts.length === 0;
        if (clear) go();
        else setFound(check);
      })
      .catch((e: unknown) => showToast({ kind: "error", message: toAppError(e).message }))
      .finally(() => setChecking(false));
  };

  const go = () => {
    close();
    const settings = useSettingsStore.getState();
    const folders = settings.settings?.["save_copies.folders"] ?? {};
    // Each preset remembers the folder it was last used with, on this computer.
    const remember =
      options.preset !== null && options.folder !== null ? { ...folders, [options.preset]: options.folder } : undefined;
    void settings
      .update({ save_copies: options, ...(remember !== undefined ? { "save_copies.folders": remember } : {}) })
      .catch(() => {});
    void saveCopies(asking.ids, options);
  };

  const numberField = (key: NumberKey) => (
    <TextField
      label={labels[key]}
      type="number"
      inputMode="numeric"
      min={RANGES[key][0]}
      max={RANGES[key][1]}
      value={numbers[key]}
      error={errorOf(key)}
      onChange={(v) => setNumber(key, v)}
    />
  );

  const sizeParts = [
    o.resize ? t.summaryLongEdge(options.long_edge) : null,
    o.limit ? t.summaryUnder(options.max_mb) : null,
  ].filter((p) => p !== null);
  const sizeNote = sizeParts.length > 0 ? sizeParts.join(", ") : t.sizeFull;

  if (found !== null) {
    const list = (heading: string, names: string[], note?: string) =>
      names.length > 0 && (
        <section className="ow-copies__found">
          <h3 className="ow-copies__heading">{heading}</h3>
          {note !== undefined && <p className="ow-copies__note">{note}</p>}
          <ul className="ow-copies__names">
            {names.slice(0, FOUND_SHOWN).map((name) => (
              <li key={name}>{name}</li>
            ))}
          </ul>
          {names.length > FOUND_SHOWN && <p className="ow-copies__note">{t.foundMore(names.length - FOUND_SHOWN)}</p>}
        </section>
      );
    return (
      <Dialog
        open
        size="xl"
        dirty
        title={t.foundTitle}
        onClose={close}
        actions={
          <>
            <p className="ow-copies__summary">{t.foundNothingSaved}</p>
            <Button onClick={() => setFound(null)}>{t.foundBack}</Button>
            <Button kind="primary" onClick={go}>
              {t.foundSave}
            </Button>
          </>
        }
      >
        <div className="ow-copies__check" data-testid="copies-check">
          {list(t.foundNoKeyword(found.no_keyword.length), found.no_keyword, t.foundNoKeywordNote(options.need_keywords.join(", ")))}
          {list(t.foundNoDate(found.no_date.length), found.no_date, t.foundNoDateNote)}
          {list(
            t.foundSmall(found.small.length, options.long_edge),
            found.small.map((p) => t.foundSmallName(p.name, p.width, p.height)),
            t.foundSmallNote,
          )}
          {list(t.foundParts(found.parts.length), found.parts, t.foundPartsNote)}
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      open
      size="xl"
      dirty={dirty}
      title={asking.ids.length === 1 ? t.titleOne(asking.name) : t.titleMany(asking.ids.length)}
      onClose={close}
      actions={
        <>
          <p id={summaryId} className="ow-copies__summary" data-testid="copies-summary">
            {copiesSummary(options, asking.ids.length)}
          </p>
          <Button onClick={close}>{t.cancel}</Button>
          <Button kind="primary" disabledReason={blocked} aria-describedby={summaryId} onClick={save}>
            {t.save}
          </Button>
        </>
      }
    >
      <PresetRow options={options} base={base} blocked={firstBad !== undefined} onUse={applyPreset} onNamed={setBase} onGone={presetGone} onFresh={freshPreset} />
      <div className="ow-copies">
        <div className="ow-copies__column">
          <Section title={t.where}>
            <div className="ow-copies__folder">
              <p className="ow-copies__path" data-testid="copies-folder">
                {o.folder ?? t.noFolder}
              </p>
              <Button size="sm" icon="folder" onClick={() => void choose()}>
                {t.choose}
              </Button>
            </div>
            <SelectField
              label={t.names}
              value={o.names}
              onChange={(v) => set({ names: v === "title" ? "title" : "original" })}
              options={[
                { value: "original", label: t.nameChoices.original },
                { value: "title", label: t.nameChoices.title },
              ]}
            />
            <p className="ow-copies__note">{t.namesHelp[o.names]}</p>
            <Checkbox label={t.manifest} description={t.manifestHelp} checked={o.manifest} onChange={(manifest) => set({ manifest })} />
          </Section>
          <Section title={t.what}>
            <RadioGroup
              label={t.what}
              hideLabel
              value={o.mode}
              onChange={(v) => set(v === "changed" ? { mode: v } : { mode: "original", format: "keep" })}
              options={[
                { value: "original", label: t.original, description: t.originalHelp },
                { value: "changed", label: t.changed, description: t.changedHelp },
              ]}
            />
            <Checkbox
              label={t.edits}
              description={changed ? t.editsHelp : t.onlyChanged}
              disabled={!changed}
              checked={o.edits}
              onChange={(edits) => set({ edits })}
            />
          </Section>
          <Section title={t.size} note={sizeNote} disabledReason={onlyChanged}>
            <Checkbox label={t.resize} description={t.resizeHelp} checked={o.resize} onChange={(resize) => set({ resize })} />
            {o.resize && numberField("long_edge")}
            <Checkbox
              label={t.limit}
              description={t.limitHelp[o.format]}
              checked={o.limit}
              onChange={(limit) => set({ limit })}
            />
            {o.limit && numberField("max_mb")}
          </Section>
        </div>
        <div className="ow-copies__column">
          <Section title={t.formatSection} note={changed ? t.formatHelp[o.format] : t.formatMakesChanged}>
            <SelectField
              label={t.format}
              value={o.format}
              onChange={(v) => {
                if (!isFormat(v)) return;
                // A new format means a changed file.
                set(v === "keep" ? { format: v } : { format: v, mode: "changed" });
              }}
              options={FORMATS.map((f) => ({ value: f, label: t.formats[f] }))}
            />
            {changed && o.format === "webp" && (
              <Checkbox
                label={t.lossless}
                description={t.losslessHelp}
                checked={o.lossless}
                onChange={(lossless) => set({ lossless })}
              />
            )}
            {changed && withQuality && (
              <>
                {numberField("quality")}
                <p className="ow-copies__note">{t.qualityHelp}</p>
              </>
            )}
            <Checkbox
              label={t.srgb}
              description={changed ? t.srgbHelp : t.srgbOnlyChanged}
              disabled={!changed}
              checked={o.srgb && changed}
              onChange={(srgb) => set({ srgb })}
            />
          </Section>
          <Section title={t.metadata} note={t.metadataHelp} disabledReason={onlyChanged}>
            <RadioGroup
              label={t.metadata}
              hideLabel
              value={o.metadata}
              onChange={(v) => set({ metadata: v === "no_location" || v === "none" ? v : "keep" })}
              options={[
                { value: "keep", label: t.metadataKeep },
                { value: "no_location", label: t.metadataNoLocation },
                { value: "none", label: t.metadataNone },
              ]}
            />
            <Checkbox
              label={t.private}
              description={t.privateHelp}
              disabled={o.metadata === "none"}
              checked={o.private && o.metadata !== "none"}
              onChange={(v) => set({ private: v })}
            />
          </Section>
          <Section title={t.album} note={changed ? t.albumHelp : t.albumHelpOriginal}>
            {ALBUM_PARTS.map((part) => {
              const noPlace = part === "place" && changed && o.metadata === "no_location";
              return (
                <Checkbox
                  key={part}
                  label={t.albumParts[part]}
                  description={noPlace ? t.albumNoPlace : undefined}
                  disabled={noPlace || (!changed && !o.sidecar)}
                  checked={o.album[part] && !noPlace}
                  onChange={(on) => set({ album: { ...o.album, [part]: on } })}
                />
              );
            })}
            <Checkbox label={t.sidecar} description={t.sidecarHelp} checked={o.sidecar} onChange={(sidecar) => set({ sidecar })} />
          </Section>
          <Section title={t.check} note={t.checkHelp} disabledReason={onlyChanged}>
            <TextField
              label={t.needKeywords}
              value={need}
              onChange={(v) => {
                setNeed(v);
                set({ need_keywords: keywordsOf(v) });
              }}
            />
            <p className="ow-copies__note">{t.needKeywordsHelp}</p>
            <Checkbox label={t.checkBox} checked={o.check && changed} onChange={(check) => set({ check })} />
          </Section>
        </div>
      </div>
    </Dialog>
  );
}

interface PresetRowProps {
  /** The dialog's choices now, numbers checked. */
  options: CopyOptions;
  /** The preset last picked, for "Changed from …". */
  base: string | null;
  /** A number is out of range, so the choices cannot be saved as a preset. */
  blocked: boolean;
  /** Fills the dialog from a preset; `folder` is the one last used with it. */
  onUse: (preset: CopyPreset, folder: string | null) => void;
  /** The choices were saved under, or renamed to, this name. */
  onNamed: (name: string) => void;
  /** The preset the choices name is not in the list any more. */
  onGone: () => void;
  /** Once the presets are read: the preset the dialog opened on, as it is now. */
  onFresh: (p: CopyPreset) => void;
}

/**
 * The first row of the dialog (issue 313): the preset picker, Save as
 * preset…, and a menu to rename, delete, write to a file and read from one.
 */
function PresetRow({ options, base, blocked, onUse, onNamed, onGone, onFresh }: PresetRowProps) {
  const own = useSettingsStore((s) => s.settings?.["save_copies.presets"]) ?? NO_PRESETS;
  const folders = useSettingsStore((s) => s.settings?.["save_copies.folders"]) ?? NO_FOLDERS;
  // Null until they are read, so a preset is not taken for gone too soon.
  const [loaded, setBuiltIn] = useState<CopyPreset[] | null>(null);
  const [naming, setNaming] = useState<{ kind: "save" | "rename"; name: string; of?: string } | null>(null);
  const [nameError, setNameError] = useState<string | null>(null);

  useEffect(() => {
    let gone = false;
    api()
      .invoke("file_copy_presets")
      .then((list) => {
        if (!gone) setBuiltIn(list);
      })
      .catch(() => {
        if (!gone) setBuiltIn([]);
      });
    return () => {
      gone = true;
    };
  }, []);

  const builtIn = loaded ?? NO_PRESETS;
  const all = [...builtIn, ...own];
  const picked = options.preset;
  const stale = loaded !== null && picked !== null && !all.some((p) => p.name === picked);
  useEffect(() => {
    if (stale) onGone();
  }, [stale, onGone]);
  // Only the preset the dialog opened on, once: a later pick sets its own.
  const opened = useRef<string | null | undefined>(undefined);
  useEffect(() => {
    if (loaded === null || opened.current !== undefined) return;
    opened.current = picked;
    const now = [...loaded, ...own].find((p) => p.name === picked);
    if (now !== undefined) onFresh(now);
  }, [loaded, own, picked, onFresh]);
  const mine = own.find((p) => p.name === picked);
  const taken = (name: string, but?: string) =>
    all.some((p) => p.name !== but && p.name.toLowerCase() === name.toLowerCase());
  const fail = (e: unknown) => showToast({ kind: "error", message: toAppError(e).message });
  // The settings store keeps a failure to itself, so it is asked for here:
  // a preset that was not stored must not be reported as saved.
  const store = async (
    list: CopyPreset[],
    extra: Partial<Record<"save_copies.folders", Record<string, string>>> = {},
  ) => {
    await useSettingsStore.getState().update({ "save_copies.presets": list, ...extra });
    const failed = useSettingsStore.getState().error;
    if (failed !== null) throw failed;
  };

  const finishName = () => {
    if (naming === null) return;
    // The preset being renamed is no longer the one picked: nothing to do.
    if (naming.kind === "rename" && naming.of !== picked) return setNaming(null);
    const name = naming.name.trim().replace(/\s+/g, " ");
    if (name === "") return setNameError(t.presetNameNeeded);
    if (taken(name, naming.kind === "rename" ? picked ?? undefined : undefined)) return setNameError(t.presetNameTaken);
    const list =
      naming.kind === "rename"
        ? own.map((p) => (p.name === picked ? { ...p, name } : p))
        : [...own, { name, options: presetOptions(options) }];
    // A renamed preset keeps the folder it was used with.
    const moved = naming.kind === "rename" && picked !== null ? folders[picked] : undefined;
    const extra =
      moved !== undefined && picked !== null
        ? { "save_copies.folders": { ...without(folders, picked), [name]: moved } }
        : {};
    store(list, extra)
      .then(() => {
        setNaming(null);
        setNameError(null);
        onUse({ name, options: presetOptions(options) }, null);
        onNamed(name);
        if (naming.kind === "save") showToast({ kind: "info", message: t.presetSaved(name) });
      })
      .catch(fail);
  };

  const remove = () => {
    if (mine === undefined) return;
    const extra = mine.name in folders ? { "save_copies.folders": without(folders, mine.name) } : {};
    store(
      own.filter((p) => p.name !== mine.name),
      extra,
    )
      .then(() => onUse({ name: "", options: presetOptions(options) }, null))
      .catch(fail);
  };

  const write = () => {
    const preset = all.find((p) => p.name === picked);
    if (preset === undefined) return;
    api()
      .invoke("file_copy_preset_write", { preset })
      .then((path) => {
        if (path !== null) showToast({ kind: "info", message: t.presetWritten(path) });
      })
      .catch(fail);
  };

  const read = () => {
    api()
      .invoke("file_copy_preset_read")
      .then(async (preset) => {
        if (preset === null) return;
        const name = freePresetName(
          preset.name,
          all.map((p) => p.name),
        );
        const added = { name, options: presetOptions(preset.options) };
        await store([...own, added]);
        onUse(added, null);
        showToast({ kind: "info", message: t.presetReadIn(name) });
      })
      .catch(fail);
  };

  const full = own.length >= MAX_COPY_PRESETS ? t.presetFull(MAX_COPY_PRESETS) : undefined;
  const ownOnly = mine === undefined ? t.presetOwnOnly : undefined;
  const entries: MenuEntry[] = [
    {
      id: "rename",
      label: t.presetRename,
      ...(ownOnly !== undefined ? { disabledReason: ownOnly } : {}),
      onSelect: () => {
        setNameError(null);
        if (picked !== null) setNaming({ kind: "rename", name: picked, of: picked });
      },
    },
    {
      id: "delete",
      label: t.presetDelete,
      danger: true,
      ...(ownOnly !== undefined ? { disabledReason: ownOnly } : {}),
      onSelect: remove,
    },
    "separator",
    {
      id: "write",
      label: t.presetWrite,
      ...(picked === null ? { disabledReason: t.presetPickFirst } : {}),
      onSelect: write,
    },
    { id: "read", label: t.presetRead, ...(full !== undefined ? { disabledReason: full } : {}), onSelect: read },
  ];

  return (
    <div className="ow-copies__presets">
      <div className="ow-copies__preset-row">
        <SelectField
          label={t.preset}
          value={picked ?? ""}
          onChange={(name) => {
            const p = all.find((x) => x.name === name);
            if (p !== undefined) onUse(p, folders[p.name] ?? null);
          }}
          options={[
            ...(picked === null ? [{ value: "", label: t.presetNone }] : []),
            ...builtIn.map((p) => ({ value: p.name, label: t.presetBuiltIn(p.name) })),
            ...own.map((p) => ({ value: p.name, label: p.name })),
          ]}
        />
        <Button
          size="sm"
          disabledReason={full ?? (blocked ? t.presetFixNumber : undefined)}
          onClick={() => {
            setNameError(null);
            setNaming({ kind: "save", name: "" });
          }}
        >
          {t.presetSaveAs}
        </Button>
        <MenuButton label={t.presetMore} icon="more" entries={entries} />
      </div>
      {picked === null && base !== null && base !== "" && <p className="ow-copies__note">{t.presetChanged(base)}</p>}
      {naming !== null && (naming.kind === "save" || naming.of === picked) && (
        <form
          className="ow-copies__preset-row"
          aria-label={naming.kind === "save" ? t.presetNameSave : t.presetNameRename}
          onSubmit={(e) => {
            e.preventDefault();
            finishName();
          }}
        >
          <TextField
            label={t.presetName}
            value={naming.name}
            maxLength={MAX_PRESET_NAME_CHARS}
            autoFocus
            error={nameError ?? undefined}
            onChange={(name) => setNaming({ ...naming, name })}
          />
          <Button size="sm" kind="primary" type="submit">
            {naming.kind === "save" ? t.presetNameSave : t.presetNameRename}
          </Button>
          <Button size="sm" onClick={() => setNaming(null)}>
            {t.cancel}
          </Button>
        </form>
      )}
    </div>
  );
}

const NO_PRESETS: CopyPreset[] = [];

/** The folders remembered per preset, without one name. */
function without(folders: Record<string, string>, name: string): Record<string, string> {
  return Object.fromEntries(Object.entries(folders).filter(([k]) => k !== name));
}
const NO_FOLDERS: Record<string, string> = {};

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
