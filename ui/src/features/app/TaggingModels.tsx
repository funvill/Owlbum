import { useEffect, useRef, useState, type ReactNode } from "react";
import { api, toAppError } from "../../api";
import type { HfModel } from "../../api/bindings/HfModel";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { ModelsState } from "../../api/bindings/ModelsState";
import { Button, ProgressBar, SearchBox } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import { LicenceNote } from "./LicenceNote";
import { modelSize } from "./taggers";

interface ModelActionsProps {
  model: ModelInfo;
  state: ModelsState;
  /** A tagger of this model is in the not-working set. */
  notWorking: boolean;
  /** Offer Remove for an installed model (the models list; a tagger's row leaves it out). */
  removable: boolean;
  onAsk: () => void;
  onCancel: () => void;
  onRemove?: () => void;
}

/** What sits at the right of a model (the table under "Settings → Photo tagging"). */
export function ModelActions({ model, state, notWorking, removable, onAsk, onCancel, onRemove }: ModelActionsProps) {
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
  const remove = removable && onRemove !== undefined && (
    <Button size="sm" danger aria-label={t.models.removeLabel(model.label)} onClick={onRemove}>
      {t.remove}
    </Button>
  );
  // A model added from this computer is never downloaded (issue 310): when it is not usable, it is added again.
  if (model.local && model.state !== "ok" && model.state !== "checking" && model.state !== "unverified") {
    return (
      <>
        <span className="ow-settings__note">{t.models.addAgain}</span>
        {remove}
      </>
    );
  }
  switch (model.state) {
    case "absent":
      return (
        <Button size="sm" disabledReason={busy} onClick={onAsk}>
          {t.download}
        </Button>
      );
    case "partial":
      return (
        <>
          <Button size="sm" disabledReason={busy} onClick={onAsk}>
            {t.continueDownload}
          </Button>
          {remove}
        </>
      );
    case "unverified":
    case "checking":
      return <span className="ow-settings__note">{t.checking}</span>;
    case "damaged":
      return (
        <>
          <Button size="sm" disabledReason={busy} onClick={onAsk}>
            {t.downloadAgain}
          </Button>
          {remove}
        </>
      );
    case "ok":
      return (
        <>
          {notWorking && !model.local && (
            <Button size="sm" disabledReason={busy} onClick={onAsk}>
              {t.downloadAgain}
            </Button>
          )}
          {remove}
        </>
      );
  }
}

interface ConfirmProps {
  /** The question, also the group's name. */
  question: string;
  confirm: string;
  /** The model's licence, shown before its download (issue 329). */
  licence?: ReactNode;
  /** Deletes something: the button is red and Cancel has the focus. */
  danger?: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}

/**
 * A strip that asks before an action: "Download {label}, {size}, from
 * Hugging Face?" with Cancel and Download, which has the focus; a removal
 * focuses Cancel.
 */
export function ConfirmStrip({ question, confirm, licence, danger = false, onCancel, onConfirm }: ConfirmProps) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    box.current?.querySelector<HTMLButtonElement>("[data-confirm]")?.focus();
  }, [question]);
  return (
    <div ref={box} className="ow-settings__confirm" role="group" aria-label={question}>
      <span>
        {question} {licence}
      </span>
      <Button data-confirm={danger ? "" : undefined} onClick={onCancel}>
        {t.cancel}
      </Button>
      {danger ? (
        <Button danger onClick={onConfirm}>
          {confirm}
        </Button>
      ) : (
        <Button kind="primary" data-confirm onClick={onConfirm}>
          {confirm}
        </Button>
      )}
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
export function ModelSearch({ onAdd }: ModelSearchProps) {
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
      {asking !== null && (
        <ConfirmStrip
          question={w.confirm(asking.repo, asking.bytes !== null ? modelSize(asking.bytes) : w.sizeUnknown, asking.licence ?? w.noLicence)}
          confirm={w.confirmAdd}
          licence={<LicenceNote licence={asking.licence} repo={asking.repo} />}
          onCancel={() => setAsking(null)}
          onConfirm={() => confirm(asking)}
        />
      )}
    </div>
  );
}
