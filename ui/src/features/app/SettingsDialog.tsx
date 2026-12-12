import { useEffect, useState, type KeyboardEvent, type ReactNode } from "react";
import { api, toAppError } from "../../api";
import type { Association } from "../../api/bindings/Association";
import type { CacheUsage } from "../../api/bindings/CacheUsage";
import type { SettingsPatch } from "../../api";
import { Button, Checkbox, Dialog, RadioGroup, SelectField, Tabs, TextField, showToast } from "../../controls";
import { settingsText as t, updateText } from "../../text/app";
import { availableLanguages, chooseLanguage, languageName, systemLanguages } from "../../text/i18n/languages";
import { formatDate } from "../../text/i18n/locale";
import { formatSize } from "../details/facts";
import { refreshEditStatus } from "../edit/save";
import { bin } from "../files/actions";
import { updateCommand } from "./lifecycle";
import { useSettingsStore } from "./settings";
import { SETTINGS_TABS, showSettingsTab, useSettingsOpen, type SettingsSection } from "./settingsOpen";
import { FieldsSettings } from "./FieldsSettings";
import { TaggingSettings } from "./TaggingSettings";
import "./SettingsDialog.css";

/** The cache limit's range, in whole GB (docs/08, "Settings dialog"). */
export const CACHE_LIMIT = { min: 1, max: 1000 } as const;

/** The cache limit typed, as a whole number in range, or null. */
export function parseLimit(text: string): number | null {
  if (!/^\s*\d+\s*$/.test(text)) return null;
  const n = Number(text);
  return n >= CACHE_LIMIT.min && n <= CACHE_LIMIT.max ? n : null;
}

const pad = (n: number) => String(n).padStart(2, "0");

/** "today at 09:14", or "27 Nov 2026 at 09:14", or "never". */
export function lastChecked(ms: number | null, now: Date = new Date()): string {
  if (ms === null) return t.never;
  const at = new Date(ms);
  const time = `${pad(at.getHours())}:${pad(at.getMinutes())}`;
  if (at.toDateString() === now.toDateString()) return t.today(time);
  const day = formatDate(at, {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
  return t.onDay(day, time);
}

/**
 * Open pictures with Owlbum (docs/08-desktop-and-release.md, "Opening
 * pictures"): read from the registry when the dialog opens; shown only
 * where it is offered (Windows).
 */
function OpenPictures() {
  const [state, setState] = useState<Association | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api()
      .invoke("app_associate_status")
      .then(setState)
      .catch(() => setState(null));
  }, []);
  if (state === null || !state.available) return null;
  const change = async (on: boolean) => {
    setBusy(true);
    try {
      const now = await api().invoke("app_associate", { on });
      setState(now);
      if (now.on) showToast({ kind: "info", message: t.openPicturesConfirm });
    } catch (e) {
      showToast({ kind: "error", message: t.couldNotKeep(toAppError(e).message) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Checkbox
      label={t.openPictures}
      description={t.openPicturesNote}
      checked={state.on}
      disabled={busy}
      onChange={(on) => void change(on)}
    />
  );
}

/** Theme and language (issues 75 and 76). */
function Appearance({ theme, language }: { theme: string; language: string | null }) {
  const [changedLanguage, setChangedLanguage] = useState(false);
  const languages = availableLanguages();
  const system = chooseLanguage(null, systemLanguages(), languages);
  return (
    <>
      <RadioGroup
        label={t.theme}
        value={theme}
        options={[
          { value: "system", label: t.themeSystem, description: t.themeSystemNote },
          { value: "dark", label: t.themeDark },
          { value: "light", label: t.themeLight },
        ]}
        onChange={(v) => {
          if (v === "system" || v === "dark" || v === "light") void save({ theme: v });
        }}
      />
      <SelectField
        label={t.language}
        value={language ?? ""}
        options={[
          { value: "", label: t.languageSystem(languageName(system)) },
          ...languages.map((tag) => ({ value: tag, label: languageName(tag) })),
        ]}
        onChange={(v) => {
          void save({ language: v === "" ? null : v }).then((ok) => setChangedLanguage(ok));
        }}
      />
      {changedLanguage && <p className="ow-settings__note">{t.languageNote}</p>}
    </>
  );
}

/** The slideshow intervals offered, in seconds, with the saved one if it is not among them. */
export function intervalChoices(saved: number): number[] {
  const offered = [2, 3, 5, 8, 10, 15, 20, 30, 60];
  return offered.includes(saved) ? offered : [...offered, saved].sort((a, b) => a - b);
}

/** Saves a change; a refused one shows "Couldn't keep the setting: <reason>". */
async function save(patch: SettingsPatch): Promise<boolean> {
  const store = useSettingsStore.getState();
  await store.update(patch);
  const error = useSettingsStore.getState().error;
  if (error !== null) {
    showToast({ kind: "error", message: t.couldNotKeep(error.message) });
    return false;
  }
  return true;
}

/** The thumbnail cache: its use, its limit and Clear cache. */
function CacheControls({ limitGb }: { limitGb: number }) {
  const [usage, setUsage] = useState<CacheUsage | null>(null);
  const [limit, setLimit] = useState(String(limitGb));
  const [limitError, setLimitError] = useState<string | undefined>(undefined);
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);

  const readUsage = () =>
    api()
      .invoke("app_cache_usage")
      .then(setUsage, (e: unknown) => showToast({ kind: "error", message: toAppError(e).message }));
  // Read when the dialog opens; the parent keys this on the limit, so a new
  // limit starts it afresh.
  useEffect(() => {
    void readUsage();
  }, []);

  const commit = async () => {
    const n = parseLimit(limit);
    if (n === null) {
      setLimit(String(limitGb));
      setLimitError(t.cacheRange);
      return;
    }
    setLimitError(undefined);
    if (n === limitGb) return;
    if (await save({ "cache.limit_gb": n })) void readUsage();
    else setLimit(String(limitGb));
  };

  const clear = async () => {
    setBusy(true);
    try {
      const done = await api().invoke("app_cache_clear");
      showToast({
        kind: "info",
        message: t.cleared(formatSize(done.bytes_freed)),
      });
    } catch (e) {
      showToast({ kind: "error", message: toAppError(e).message });
    } finally {
      setBusy(false);
      setConfirming(false);
      void readUsage();
    }
  };

  const used = usage === null ? t.cacheUnknown : formatSize(usage.bytes);
  return (
    <div className="ow-settings__cache">
      <div className="ow-settings__cache-row">
        <span className="ow-settings__cache-use">{t.cacheUses(used)}</span>
        <TextField
          label={t.cacheLimit}
          hideLabel
          type="number"
          className="ow-settings__limit"
          min={CACHE_LIMIT.min}
          max={CACHE_LIMIT.max}
          value={limit}
          error={limitError}
          onChange={setLimit}
          onBlur={() => void commit()}
          onKeyDown={(e: KeyboardEvent<HTMLInputElement>) => {
            if (e.key === "Enter") void commit();
          }}
        />
        <span>{t.cacheUnit}</span>
        <Button onClick={() => setConfirming(true)}>{t.clearCache}</Button>
      </div>
      <p className="ow-settings__note">{t.cacheNote}</p>
      {confirming && (
        <div className="ow-settings__confirm" role="group" aria-label={t.clearCache}>
          <span>{t.clearConfirm(used)}</span>
          <Button data-autofocus onClick={() => setConfirming(false)}>
            {t.clearCancel}
          </Button>
          <Button danger busy={busy} onClick={() => void clear()}>
            {t.clear}
          </Button>
        </div>
      )}
    </div>
  );
}

interface SettingsDialogProps {
  open: boolean;
  onClose: () => void;
}

/**
 * The Settings dialog (docs/08-desktop-and-release.md, "Settings dialog").
 * Every change is saved at once through `app_settings_set`; there is no
 * Save button. Only the Photo info tab writes to the album (its list of
 * fields, issue 311); the rest works in a view-only album. The settings are grouped in tabs (owner's feedback on
 * 0.2.2, issue 268); it opens at the tab last used.
 */
export function SettingsDialog({ open, onClose }: SettingsDialogProps) {
  return (
    <Dialog
      open={open}
      title={t.title}
      size="settings"
      onClose={onClose}
      actions={<Button onClick={onClose}>{t.close}</Button>}
    >
      <SettingsBody />
    </Dialog>
  );
}

/** Read when drawn, so the labels follow the language. */
const tabLabel = (tab: SettingsSection): string =>
  ({
    general: t.general,
    editing: t.editing,
    appearance: t.appearance,
    maps: t.maps,
    fields: t.fields,
    tagging: t.tagging,
    updates: t.updates,
  })[tab];

const isSection = (v: string): v is SettingsSection => (SETTINGS_TABS as readonly string[]).includes(v);

function SettingsBody() {
  const settings = useSettingsStore((s) => s.settings);
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    void useSettingsStore.getState().load();
    api()
      .invoke("app_version")
      .then((v) => setVersion(v.version))
      .catch(() => setVersion(null));
  }, []);
  const section = useSettingsOpen((s) => s.section) ?? "general";
  if (settings === null) return null;

  const panels: Record<SettingsSection, () => ReactNode> = {
    general: () => (
      <>
        <Checkbox
          label={t.reopenLast}
          checked={settings.reopen_last}
          onChange={(on) => void save({ reopen_last: on })}
        />
        <OpenPictures />
        <h3 className="ow-settings__subheading">{t.cache}</h3>
        <CacheControls key={settings["cache.limit_gb"]} limitGb={settings["cache.limit_gb"]} />
      </>
    ),
    editing: () => (
      <>
        <RadioGroup
          label={t.editTarget}
          value={settings.edit_target}
          options={[
            {
              value: "album",
              label: t.editAlbum,
              description: t.editAlbumNote,
            },
            { value: "file", label: t.editFile, description: t.editFileNote },
          ]}
          onChange={(v) => {
            if (v !== "album" && v !== "file") return;
            void save({ edit_target: v }).then((ok) => {
              // What waits to be saved depends on the setting.
              if (ok) void refreshEditStatus();
            });
          }}
        />
        <Checkbox
          label={t.saveAllAsk}
          checked={settings["save_all.ask"]}
          onChange={(on) => void save({ "save_all.ask": on })}
        />
        <Checkbox
          label={t.trashAsk(bin())}
          checked={settings["trash.ask"]}
          onChange={(on) => void save({ "trash.ask": on })}
        />
      </>
    ),
    appearance: () => (
      <>
        <Appearance theme={settings.theme} language={settings.language} />
        <RadioGroup
          label={t.gridPlace}
          value={settings["panel.grid_place"]}
          options={[
            { value: "left", label: t.gridLeft },
            { value: "bottom", label: t.gridBottom },
          ]}
          onChange={(v) => {
            if (v === "left" || v === "bottom") void save({ "panel.grid_place": v, "panel.grid_shown": true });
          }}
        />
        <SelectField
          label={t.slideshowInterval}
          value={String(settings["slideshow.interval"])}
          options={intervalChoices(settings["slideshow.interval"]).map((n) => ({ value: String(n), label: t.seconds(n) }))}
          onChange={(v) => void save({ "slideshow.interval": Number(v) })}
        />
      </>
    ),
    maps: () => (
      <Checkbox
        label={t.mapsOnline}
        description={t.mapsNote}
        checked={settings.maps_online === true}
        onChange={(on) => void save({ maps_online: on })}
      />
    ),
    fields: () => <FieldsSettings />,
    tagging: () => <TaggingSettings />,
    updates: () => (
      <>
        <Checkbox
          label={t.updatesAuto}
          checked={settings["updates.auto"]}
          onChange={(on) => void save({ "updates.auto": on })}
        />
        <p className="ow-settings__note">{t.versionLine(version ?? "", lastChecked(settings["updates.last_check"]))}</p>
        <div>
          <Button size="sm" onClick={() => updateCommand("app_check_updates")}>
            {updateText.checkNow}
          </Button>
        </div>
      </>
    ),
  };

  return (
    <Tabs
      label={t.tabs}
      tabs={SETTINGS_TABS.map((value) => ({ value, label: tabLabel(value) }))}
      value={section}
      onChange={(v) => {
        if (isSection(v)) showSettingsTab(v);
      }}
    >
      {panels[section]()}
    </Tabs>
  );
}
