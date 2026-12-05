import { useEffect, useRef, useState } from "react";
import { api, toAppError } from "../../api";
import type { HfModel } from "../../api/bindings/HfModel";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { ModelsState } from "../../api/bindings/ModelsState";
import type { TaggerList } from "../../api/bindings/TaggerList";
import { Button, SelectField } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import { AddTagger } from "./AddTagger";
import { TaggerRow } from "./TaggerRow";
import { ConfirmStrip, ModelActions } from "./TaggingModels";
import { canMean, modelSize, renamed } from "./taggers";
import "./TaggingSettings.css";

export { modelSize, modelSpeed } from "./taggers";

/**
 * The Photo tagging tab of Settings: the list of taggers with Add tagger…,
 * the tagger search by meaning uses, and the models on this computer
 * (docs/07-tagging.md, "Settings → Photo tagging"; issue 284). The Settings
 * dialog only gives it a place. It reads `tagging_models` when it opens and
 * again when a download ends; the progress bar follows `download_progress`.
 * Nothing here polls.
 */
export function TaggingSettings() {
  const [state, setState] = useState<ModelsState | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<ModelInfo | null>(null);
  const [removing, setRemoving] = useState<ModelInfo | null>(null);
  const [adding, setAdding] = useState(false);
  const addButton = useRef<HTMLDivElement>(null);
  const focusAdd = useRef(false);
  /** A model whose Remove strip was cancelled: its Remove button gets the focus back. */
  const focusRemove = useRef<string | null>(null);
  const modelsBox = useRef<HTMLElement>(null);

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

  // Add tagger… gets the focus back when the flow closes or a tagger goes.
  useEffect(() => {
    if (!adding && focusAdd.current) {
      focusAdd.current = false;
      addButton.current?.querySelector("button")?.focus();
    }
    if (focusRemove.current !== null && state !== null) {
      const label = t.models.removeLabel(focusRemove.current);
      focusRemove.current = null;
      [...(modelsBox.current?.querySelectorAll<HTMLElement>("button") ?? [])].find((b) => b.getAttribute("aria-label") === label)?.focus();
    }
  });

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

  const showList = (list: TaggerList) => setState((s) => (s === null ? s : { ...s, taggers: list }));

  /** A change to the list: the reply is the list as saved. Resolves to the refusal's message, or null. */
  const change = async (run: () => Promise<TaggerList>): Promise<string | null> => {
    setActionError(null);
    try {
      showList(await run());
      // A change to the list clears the not-working set; read it again.
      void read();
      return null;
    } catch (e) {
      const message = toAppError(e).message;
      setActionError(message);
      return message;
    }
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
  const addModel = async (found: HfModel): Promise<ModelInfo | null> => {
    setActionError(null);
    let added: ModelInfo;
    try {
      added = await api().invoke("tagging_custom_add", { repo: found.repo, revision: found.revision });
    } catch (e) {
      setActionError(toAppError(e).message);
      return null;
    }
    await read();
    if (added.state !== "ok" && state.downloading === null) download(added);
    return added;
  };

  const taggers = state.taggers.taggers;
  const error = actionError ?? state.error;
  // A model downloading shows here too, so a download no tagger uses yet can be followed and cancelled.
  const onDisk = state.models.filter((m) => m.state !== "absent" || state.downloading?.model === m.id);
  return (
    <div className="ow-tagging-settings">
      <p className="ow-settings__note">{t.intro}</p>
      <section className="ow-tagging-settings__part" aria-labelledby="ow-taggers-title">
        <h4 id="ow-taggers-title" className="ow-settings__subheading">
          {t.taggers}
        </h4>
        {taggers.length === 0 ? (
          <p className="ow-settings__note">{t.noTaggers}</p>
        ) : (
          <ul className="ow-tagging-settings__list" aria-labelledby="ow-taggers-title">
            {taggers.map((x, i) => (
              <TaggerRow
                key={x.id}
                tagger={x}
                index={i}
                state={state}
                onAsk={setConfirming}
                onCancelDownload={() => void act(() => api().invoke("tagging_download_cancel"))}
                onPause={(paused) => void change(() => api().invoke("tagging_tagger_pause", { id: x.id, paused }))}
                onRename={(name) => change(() => api().invoke("tagging_tagger_update", { id: x.id, tagger: renamed(x, name) }))}
                onMove={(to) => void change(() => api().invoke("tagging_tagger_move", { id: x.id, to }))}
                onAddModel={addModel}
                onEdited={(list) => {
                  showList(list);
                  // A change to the list clears the not-working set; read it again.
                  void read();
                }}
                onRemove={() => {
                  focusAdd.current = true;
                  void change(() => api().invoke("tagging_tagger_remove", { id: x.id }));
                }}
              />
            ))}
          </ul>
        )}
        {adding ? (
          <AddTagger
            state={state}
            onAddModel={addModel}
            onModelsChanged={() => void read()}
            onAdded={(list) => {
              showList(list);
              focusAdd.current = true;
              setAdding(false);
            }}
            onClose={() => {
              focusAdd.current = true;
              setAdding(false);
            }}
          />
        ) : (
          <div ref={addButton}>
            <Button
              onClick={() => {
                setActionError(null);
                setAdding(true);
              }}
            >
              {t.add.open}
            </Button>
          </div>
        )}
      </section>
      <MeaningChoice state={state} onChange={(id) => void change(() => api().invoke("tagging_tagger_meaning", { id }))} />
      {onDisk.length > 0 && (
        <section ref={modelsBox} className="ow-tagging-settings__part" aria-labelledby="ow-tagging-models-title">
          <h4 id="ow-tagging-models-title" className="ow-settings__subheading">
            {t.models.title}
          </h4>
          <ul className="ow-tagging-settings__list" aria-labelledby="ow-tagging-models-title">
            {onDisk.map((m) => {
              const users = taggers.filter((x) => x.model_id === m.id);
              return (
                <li key={m.id} className="ow-tagging-settings__row">
                  <span className="ow-check__text">
                    <span className="ow-check__label">
                      <strong>{m.label}</strong>
                    </span>
                    <span className="ow-check__description">
                      {t.customDetails(modelSize(m.bytes), m.licence)}
                      {" · "}
                      {users.length > 0 ? t.models.usedBy(users.map((x) => x.name).join(", ")) : t.models.unused}
                    </span>
                  </span>
                  <div className="ow-tagging-settings__actions">
                    <ModelActions
                      model={m}
                      state={state}
                      notWorking={users.some((x) => state.not_working.includes(x.id))}
                      removable
                      onAsk={() => setConfirming(m)}
                      onCancel={() => void act(() => api().invoke("tagging_download_cancel"))}
                      onRemove={() => setRemoving(m)}
                    />
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {confirming !== null && (
        <ConfirmStrip
          question={t.confirm(confirming.label, modelSize(confirming.bytes))}
          confirm={t.download}
          onCancel={() => setConfirming(null)}
          onConfirm={() => download(confirming)}
        />
      )}
      {removing !== null && (
        <ConfirmStrip
          question={t.models.confirm(
            removing.label,
            taggers
              .filter((x) => x.model_id === removing.id)
              .map((x) => x.name)
              .join(", "),
          )}
          confirm={t.remove}
          danger
          onCancel={() => {
            focusRemove.current = removing.label;
            setRemoving(null);
          }}
          onConfirm={() => {
            const m = removing;
            setRemoving(null);
            void act(() => api().invoke("tagging_remove", { model: m.id }));
          }}
        />
      )}
      {error !== null && (
        <p className="ow-tagging-settings__error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

interface MeaningChoiceProps {
  state: ModelsState;
  onChange: (id: string | null) => void;
}

/** Which tagger search by meaning uses: one the user picks, or the first that can. */
function MeaningChoice({ state, onChange }: MeaningChoiceProps) {
  const w = t.meaning;
  const list = state.taggers;
  const able = list.taggers.filter((x) => canMean(x, state.models));
  if (able.length === 0) {
    return <p className="ow-settings__note">{w.none}</p>;
  }
  const now = list.taggers.find((x) => x.id === list.meaning);
  return (
    <SelectField
      label={w.label}
      value={list.meaning_choice ?? ""}
      options={[
        { value: "", label: list.meaning_choice === null && now !== undefined ? w.firstNamed(now.name) : w.first },
        ...able.map((x) => ({ value: x.id, label: x.name })),
      ]}
      onChange={(v) => onChange(v === "" ? null : v)}
    />
  );
}
