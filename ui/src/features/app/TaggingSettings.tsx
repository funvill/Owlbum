import { useEffect, useRef, useState } from "react";
import { api, toAppError } from "../../api";
import type { HfModel } from "../../api/bindings/HfModel";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { ModelsState } from "../../api/bindings/ModelsState";
import type { TaggerDraft } from "../../api/bindings/TaggerDraft";
import { Button, ProgressBar, SearchBox } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import "./TaggingSettings.css";

/**
 * The three groups of earlier versions. Each is the tagger whose id is the
 * group's (docs/07-tagging.md, "Taggers"); the tagger list itself is issue 284.
 */
export type Group = "describe" | "keywords" | "species";

const GROUPS: readonly Group[] = ["describe", "keywords", "species"];

/** The group a model's taggers fall in: by its method, and for Match words by its own list. */
export function groupOf(m: ModelInfo): Group {
  if (m.method === "describe") return "describe";
  if (m.method === "match_words" && m.words !== "species") return "keywords";
  return "species";
}

/** The model of a group's tagger, or null when the group has none (Off). */
export function chosenIn(state: ModelsState, group: Group): string | null {
  return state.taggers.taggers.find((x) => x.id === group)?.model_id ?? null;
}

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

/**
 * The Photo tagging tab of Settings: the model choices, downloads and
 * removal (docs/07-tagging.md, "Settings → Photo tagging"). The Settings
 * dialog only gives it a place. It reads `tagging_models` when it opens and
 * again when a download ends; the progress bar follows `download_progress`.
 * Nothing here polls.
 */
export function TaggingSettings() {
  const [state, setState] = useState<ModelsState | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<ModelInfo | null>(null);

  const read = () =>
    api()
      .invoke("tagging_models")
      .then((s) => {
        setState(s);
        setLoadError(null);
      })
      .catch((e: unknown) => setLoadError(toAppError(e).message));

  useEffect(() => {
    void read();
    let stop: (() => void) | undefined;
    let gone = false;
    void api()
      .listen("download_progress", (p) => {
        if (p.finished) {
          void read();
          return;
        }
        setState((s) =>
          s === null ? s : { ...s, downloading: { model: p.model, received: p.received, total: p.total }, error: null },
        );
      })
      .then((u) => {
        if (gone) u();
        else stop = u;
      });
    return () => {
      gone = true;
      stop?.();
    };
  }, []);

  if (state === null) {
    return loadError === null ? (
      <p className="ow-settings__note">{t.loading}</p>
    ) : (
      <p className="ow-tagging-settings__error" role="alert">
        {loadError}
      </p>
    );
  }

  /** Runs an action; its error shows under the section. */
  const act = async (run: () => Promise<unknown>, reread = true) => {
    setActionError(null);
    let ok = true;
    try {
      await run();
    } catch (e) {
      ok = false;
      setActionError(toAppError(e).message);
    }
    if (reread) await read();
    return ok;
  };

  /** Chooses a group's model: its tagger is added, changed, or removed for Off. */
  const choose = (group: Group, id: string | null) => {
    const before = state.taggers;
    const exists = before.taggers.some((x) => x.id === group);
    const model = state.models.find((m) => m.id === id);
    const draft = (m: ModelInfo): TaggerDraft => ({
      name: t.taggerNames[group],
      method: m.method,
      model_id: m.id,
      options: { words: null, own_words: [], threshold: null, max_labels: null },
    });
    // Shown at once; the reply is the truth, so a refusal puts it back.
    const shown = model === undefined
      ? before.taggers.filter((x) => x.id !== group)
      : exists
        ? before.taggers.map((x) => (x.id === group ? { ...x, model_id: model.id, method: model.method } : x))
        : [...before.taggers, { ...draft(model), id: group, paused: false }];
    setState({ ...state, taggers: { ...before, taggers: shown } });
    setActionError(null);
    const call =
      model === undefined
        ? exists
          ? api().invoke("tagging_tagger_remove", { id: group })
          : api().invoke("tagging_taggers")
        : exists
          ? api().invoke("tagging_tagger_update", { id: group, tagger: draft(model) })
          : api().invoke("tagging_tagger_add", { tagger: draft(model) });
    call.then(
      (saved) => setState((s) => (s === null ? s : { ...s, taggers: saved })),
      (e: unknown) => {
        setState((s) => (s === null ? s : { ...s, taggers: before }));
        setActionError(toAppError(e).message);
      },
    );
  };

  const download = (m: ModelInfo) => {
    setConfirming(null);
    void act(() => api().invoke("tagging_download", { model: m.id }), false).then((ok) => {
      if (!ok) return;
      setState((s) =>
        s === null ? s : { ...s, downloading: { model: m.id, received: m.bytes_present, total: m.bytes }, error: null },
      );
    });
  };

  /** Add from the search: pin the model, then download it (the Add strip asked about the size). */
  const add = async (found: HfModel): Promise<boolean> => {
    setActionError(null);
    let added: ModelInfo;
    try {
      added = await api().invoke("tagging_custom_add", { repo: found.repo, revision: found.revision });
    } catch (e) {
      setActionError(toAppError(e).message);
      return false;
    }
    await read();
    if (added.state !== "ok" && state.downloading === null) download(added);
    return true;
  };

  const error = actionError ?? state.error;
  return (
    <div className="ow-tagging-settings">
      <p className="ow-settings__note">{t.intro}</p>
      {GROUPS.map((group) => (
        <PartGroup
          key={group}
          part={group}
          state={state}
          onChoose={(id) => choose(group, id)}
          onAsk={setConfirming}
          onCancel={() => void act(() => api().invoke("tagging_download_cancel"))}
          onRemove={(m) => void act(() => api().invoke("tagging_remove", { model: m.id }))}
        />
      ))}
      <ModelSearch onAdd={add} />
      {confirming !== null && (
        <ConfirmStrip model={confirming} onCancel={() => setConfirming(null)} onDownload={() => download(confirming)} />
      )}
      {error !== null && (
        <p className="ow-tagging-settings__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

interface PartGroupProps {
  part: Group;
  state: ModelsState;
  onChoose: (id: string | null) => void;
  onAsk: (m: ModelInfo) => void;
  onCancel: () => void;
  onRemove: (m: ModelInfo) => void;
}

/** One part: its title, note, Off and its models, smaller first. */
function PartGroup({ part, state, onChoose, onAsk, onCancel, onRemove }: PartGroupProps) {
  const words = t.parts[part];
  const chosen = chosenIn(state, part);
  const models = state.models
    .filter((m) => groupOf(m) === part)
    .sort((a, b) => (a.size === b.size ? 0 : a.size === "smaller" ? -1 : 1));
  const name = `ow-tagging-${part}`;
  const titleId = `${name}-title`;
  return (
    <div role="radiogroup" aria-labelledby={titleId} className="ow-tagging-settings__part">
      <h4 id={titleId} className="ow-settings__subheading">
        {words.title}
      </h4>
      <p className="ow-settings__note">{words.note}</p>
      <div className="ow-tagging-settings__row">
        <Radio name={name} id={`${name}-off`} label={t.off} checked={chosen === null} onChange={() => onChoose(null)} />
      </div>
      {models.map((m) => (
        <div key={m.id} className="ow-tagging-settings__row">
          <Radio
            name={name}
            id={`${name}-${m.id}`}
            label={m.label}
            size={part === "species" ? undefined : t.sizes[m.size]}
            description={
              part === "species"
                ? t.customDetails(modelSize(m.bytes), m.licence)
                : t.details(modelSize(m.bytes), modelSpeed(m.seconds_per_photo), m.licence)
            }
            checked={chosen === m.id}
            disabled={m.state !== "ok"}
            onChange={() => onChoose(m.id)}
          />
          <div className="ow-tagging-settings__actions">
            <ModelActions
              model={m}
              state={state}
              onAsk={() => onAsk(m)}
              onCancel={onCancel}
              onRemove={() => onRemove(m)}
            />
          </div>
        </div>
      ))}
    </div>
  );
}

interface RadioProps {
  name: string;
  id: string;
  label: string;
  size?: string;
  description?: string;
  checked: boolean;
  disabled?: boolean;
  onChange: () => void;
}

/** One radio of a part, drawn like the shared radio buttons. */
function Radio({ name, id, label, size, description, checked, disabled, onChange }: RadioProps) {
  return (
    <label className="ow-check ow-check--radio">
      <span className="ow-check__box">
        <input
          type="radio"
          className="ow-check__input"
          name={name}
          checked={checked}
          disabled={disabled}
          aria-labelledby={`${id}-label`}
          aria-describedby={description !== undefined ? `${id}-description` : undefined}
          onChange={onChange}
        />
        <span className="ow-check__dot" />
      </span>
      <span className="ow-check__text">
        <span id={`${id}-label`} className="ow-check__label">
          {size === undefined ? (
            label
          ) : (
            <>
              <strong>{label}</strong> ({size})
            </>
          )}
        </span>
        {description !== undefined && (
          <span id={`${id}-description`} className="ow-check__description">
            {description}
          </span>
        )}
      </span>
    </label>
  );
}

interface ModelActionsProps {
  model: ModelInfo;
  state: ModelsState;
  onAsk: () => void;
  onCancel: () => void;
  onRemove: () => void;
}

/** What sits at the right of a model row (the table under "Settings → Photo tagging"). */
function ModelActions({ model, state, onAsk, onCancel, onRemove }: ModelActionsProps) {
  const running = state.downloading;
  if (running !== null && running.model === model.id) {
    const percent = running.total > 0 ? Math.floor((running.received / running.total) * 100) : 0;
    return (
      <>
        <div className="ow-tagging-settings__bar">
          <ProgressBar
            label={t.percent(percent)}
            name={t.downloading(model.label)}
            value={running.received}
            max={running.total}
          />
        </div>
        <Button size="sm" onClick={onCancel}>
          {t.cancel}
        </Button>
      </>
    );
  }
  const busy = running !== null ? t.busyDownloading : undefined;
  const group = groupOf(model);
  const chosen = chosenIn(state, group) === model.id;
  const notWorking = chosen && state.not_working.includes(group);
  switch (model.state) {
    case "absent":
      return (
        <Button size="sm" disabledReason={busy} onClick={onAsk}>
          {t.download}
        </Button>
      );
    case "partial":
      return (
        <Button size="sm" disabledReason={busy} onClick={onAsk}>
          {t.continueDownload}
        </Button>
      );
    case "unverified":
    case "checking":
      return <span className="ow-settings__note">{t.checking}</span>;
    case "damaged":
      return (
        <Button size="sm" disabledReason={busy} onClick={onAsk}>
          {t.downloadAgain}
        </Button>
      );
    case "ok":
      return (
        <>
          {notWorking && (
            <Button size="sm" disabledReason={busy} onClick={onAsk}>
              {t.downloadAgain}
            </Button>
          )}
          <Button size="sm" danger onClick={onRemove}>
            {t.remove}
          </Button>
        </>
      );
  }
}

interface ConfirmStripProps {
  model: ModelInfo;
  onCancel: () => void;
  onDownload: () => void;
}

/** "Download {label}, {size}, from Hugging Face?" with Cancel and Download, which has the focus. */
function ConfirmStrip({ model, onCancel, onDownload }: ConfirmStripProps) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    box.current?.querySelector<HTMLButtonElement>("[data-confirm]")?.focus();
  }, [model.id]);
  return (
    <div ref={box} className="ow-settings__confirm" role="group" aria-label={t.confirm(model.label, modelSize(model.bytes))}>
      <span>{t.confirm(model.label, modelSize(model.bytes))}</span>
      <Button onClick={onCancel}>{t.cancel}</Button>
      <Button kind="primary" data-confirm onClick={onDownload}>
        {t.download}
      </Button>
    </div>
  );
}

interface ModelSearchProps {
  /** Adds and downloads a found model; false when it could not be added. */
  onAdd: (m: HfModel) => Promise<boolean>;
}

/**
 * The search for custom models on Hugging Face (docs/07-tagging.md, "Custom
 * models"): each result with its downloads, licence and size, and Add, or
 * why Owlbum cannot run it. Add asks first.
 */
function ModelSearch({ onAdd }: ModelSearchProps) {
  const w = t.search;
  const [query, setQuery] = useState("");
  const [searched, setSearched] = useState<string | null>(null);
  const [results, setResults] = useState<HfModel[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState<HfModel | null>(null);
  const [adding, setAdding] = useState<string | null>(null);
  const latest = useRef(0);

  const search = () => {
    const q = query.trim();
    setAsking(null);
    if (q.length < 2) {
      setError(w.tooShort);
      return;
    }
    const ticket = ++latest.current;
    setBusy(true);
    setError(null);
    api()
      .invoke("tagging_hf_search", { query: q })
      .then(
        (r) => {
          if (ticket !== latest.current) return;
          setResults(r.models);
          setSearched(q);
        },
        (e: unknown) => {
          if (ticket !== latest.current) return;
          setResults(null);
          setError(toAppError(e).message);
        },
      )
      .finally(() => {
        if (ticket === latest.current) setBusy(false);
      });
  };

  const confirm = (m: HfModel) => {
    setAsking(null);
    setAdding(m.repo);
    void onAdd(m).then((ok) => {
      setAdding(null);
      if (ok) setResults((rs) => rs?.map((r) => (r.repo === m.repo ? { ...r, added: true } : r)) ?? rs);
    });
  };

  return (
    <div className="ow-tagging-settings__search">
      <form
        role="search"
        className="ow-tagging-settings__search-bar"
        onSubmit={(e) => {
          e.preventDefault();
          search();
        }}
      >
        <SearchBox label={w.label} placeholder={w.placeholder} value={query} onChange={setQuery} />
        <Button type="submit" size="sm" busy={busy}>
          {w.button}
        </Button>
      </form>
      <p className="ow-settings__note">{w.note}</p>
      {busy && <p className="ow-settings__note">{w.searching}</p>}
      {error !== null && (
        <p className="ow-tagging-settings__error" role="alert">
          {error}
        </p>
      )}
      {!busy && results !== null && results.length === 0 && searched !== null && (
        <p className="ow-settings__note">{w.none(searched)}</p>
      )}
      {results !== null && results.length > 0 && (
        <ul className="ow-tagging-settings__results" aria-label={w.results}>
          {results.map((m) => (
            <li key={m.repo} className="ow-tagging-settings__row">
              <span className="ow-check__text">
                <span className="ow-check__label">
                  <strong>{m.repo}</strong>
                </span>
                <span className="ow-check__description">
                  {[w.downloads(m.downloads), m.licence ?? w.noLicence, ...(m.bytes !== null ? [modelSize(m.bytes)] : [])].join(
                    " · ",
                  )}
                </span>
                {m.why_not !== null && <span className="ow-check__description">{w.notUsable(m.why_not)}</span>}
              </span>
              <div className="ow-tagging-settings__actions">
                {m.why_not === null &&
                  (m.added ? (
                    <span className="ow-settings__note">{w.added}</span>
                  ) : (
                    <Button size="sm" busy={adding === m.repo} aria-label={w.addLabel(m.repo)} onClick={() => setAsking(m)}>
                      {adding === m.repo ? w.adding : w.add}
                    </Button>
                  ))}
              </div>
            </li>
          ))}
        </ul>
      )}
      {asking !== null && <AddStrip model={asking} onCancel={() => setAsking(null)} onAdd={() => confirm(asking)} />}
    </div>
  );
}

interface AddStripProps {
  model: HfModel;
  onCancel: () => void;
  onAdd: () => void;
}

/** "Add {repo} ({size}, licence {licence}) and download it from Hugging Face?" with Cancel and Add, which has the focus. */
function AddStrip({ model, onCancel, onAdd }: AddStripProps) {
  const w = t.search;
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    box.current?.querySelector<HTMLButtonElement>("[data-confirm]")?.focus();
  }, [model.repo]);
  const question = w.confirm(model.repo, model.bytes !== null ? modelSize(model.bytes) : w.sizeUnknown, model.licence ?? w.noLicence);
  return (
    <div ref={box} className="ow-settings__confirm" role="group" aria-label={question}>
      <span>{question}</span>
      <Button onClick={onCancel}>{t.cancel}</Button>
      <Button kind="primary" data-confirm onClick={onAdd}>
        {w.confirmAdd}
      </Button>
    </div>
  );
}
