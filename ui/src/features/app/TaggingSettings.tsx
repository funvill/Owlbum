import { useEffect, useRef, useState } from "react";
import { api, toAppError } from "../../api";
import type { HfModel } from "../../api/bindings/HfModel";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { ModelsState } from "../../api/bindings/ModelsState";
import type { TaggerList } from "../../api/bindings/TaggerList";
import type { Tagger } from "../../api/bindings/Tagger";
import { Button, Dialog, SelectField } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import { useAlbumStore } from "../album/session";
import { useTaggingStore } from "../album/tagging";
import { taggingAbout } from "../album/TaggingBar";
import { AddTagger } from "./AddTagger";
import { AddModel } from "./AddModel";
import { ChooseModel } from "./ChooseModel";
import { Facts, JobCard } from "./JobCard";
import { changedModel, choicesFor, hasJob, jobDraft, jobOf, JOBS, named, needsDownload, RECOMMENDED, recommendedFor, toDownload, type Choice, type JobId } from "./jobs";
import { LicenceNote } from "./LicenceNote";
import { cancelDownload, downloadModels, tagOpenAlbum, unqueue, useModelQueue } from "./modelQueue";
import { TaggerRow } from "./TaggerRow";
import { ConfirmStrip, ModelActions } from "./TaggingModels";
import { canMean, modelSize, renamed } from "./taggers";
import "./TaggingSettings.css";

export { modelSize, modelSpeed } from "./taggers";

/** Change model is open, for a job not set up yet or for a tagger. */
interface Choosing {
  job: JobId;
  tagger: Tagger | null;
}

/** A download to confirm; `tag`: it was asked for on a job, so tagging starts with it. */
interface Confirming {
  model: ModelInfo;
  tag: boolean;
}

/**
 * The Photo tagging tab of Settings: the jobs that are set up, the jobs that
 * can be added, each with a recommended model, and under Advanced the form
 * for any other tagger, the tagger search by meaning uses, and the models on
 * this computer (docs/07-tagging.md, "Settings → Photo tagging"; issue 329).
 * The Settings dialog only gives it a place. It reads `tagging_models` when
 * it opens and again when a download starts or ends; the progress bar
 * follows `download_progress`. Nothing here polls.
 */
export function TaggingSettings() {
  const [state, setState] = useState<ModelsState | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<Confirming | null>(null);
  const [removing, setRemoving] = useState<ModelInfo | null>(null);
  const [adding, setAdding] = useState(false);
  const [program, setProgram] = useState(false);
  const [advanced, setAdvanced] = useState(false);
  const [choosing, setChoosing] = useState<Choosing | null>(null);
  /** The model picked with Change model for a job not set up yet, by its key. */
  const [picked, setPicked] = useState<Partial<Record<JobId, string>>>({});
  /** The jobs being set up: their buttons are busy. */
  const [settingUp, setSettingUp] = useState<readonly JobId[]>([]);
  /** What the last button did, in words. */
  const [done, setDone] = useState<string | null>(null);
  const queue = useModelQueue();
  const album = useAlbumStore((s) => s.status);
  const page = useRef<HTMLDivElement>(null);
  /** What gets the focus once it is drawn: a selector inside the page. */
  const focusNext = useRef<string | null>(null);
  /** A model whose Remove strip was cancelled: its Remove button gets the focus back. */
  const focusRemove = useRef<string | null>(null);

  const read = () =>
    api()
      .invoke("tagging_models")
      .then((s) => {
        setState({ ...s, models: named(s.models) });
        setLoadError(null);
      })
      .catch((e: unknown) => setLoadError(toAppError(e).message));

  useEffect(() => {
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

  // Read when the tab opens, and when the queue goes on to another download.
  useEffect(() => {
    void read();
  }, [queue.active]);

  useEffect(() => {
    if (focusNext.current !== null) {
      const target = document.querySelector<HTMLElement>(focusNext.current);
      if (target != null) {
        focusNext.current = null;
        target.focus();
      }
    }
    if (focusRemove.current !== null && state !== null) {
      const label = t.models.removeLabel(focusRemove.current);
      focusRemove.current = null;
      [...(document.querySelectorAll<HTMLElement>("button") ?? [])].find((b) => b.getAttribute("aria-label") === label)?.focus();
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
    try {
      await run();
    } catch (e) {
      setActionError(toAppError(e).message);
    }
    if (reread) await read();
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

  const w = t.jobs;
  const taggers = state.taggers.taggers;
  const photos = album === null ? null : album.photos;
  const canTag = album !== null && album.view_only === null;

  /** The model a job's card shows: the one picked, else the recommended one. */
  const choiceFor = (job: JobId): Choice | undefined =>
    choicesFor(job, state.models).find((c) => c.key === picked[job]) ?? recommendedFor(job, state.models);

  /** A choice's model in Owlbum's list: one that is not there yet is added from Hugging Face, at the commit it was tried at. */
  const modelOf = async (c: Choice): Promise<ModelInfo> =>
    c.model ?? (await api().invoke("tagging_custom_add", { repo: c.repo, revision: c.revision ?? "" }));

  /** Downloads what is missing and starts tagging the open album, and says which of these happens. */
  const go = async (what: string, models: readonly ModelInfo[]) => {
    const missing = models.filter(needsDownload).map((m) => m.id);
    setDone(`${what} ${album === null ? w.thenOpen : !canTag ? w.thenViewOnly : missing.length > 0 ? w.thenDownload : w.thenTag}`);
    await downloadModels(missing);
    await act(tagOpenAlbum);
  };

  /** Get, and Set up recommended: a tagger for each job, then its model, then tagging. */
  const setUp = async (jobs: readonly JobId[], useRecommended = false) => {
    if (settingUp.length > 0) return;
    setSettingUp(jobs);
    setActionError(null);
    setDone(null);
    const ready: ModelInfo[] = [];
    const names: string[] = [];
    let list = taggers;
    let refused: string | null = null;
    for (const job of jobs) {
      const choice = useRecommended ? recommendedFor(job, state.models) : choiceFor(job);
      if (choice === undefined) continue;
      try {
        const model = await modelOf(choice);
        const before = new Set(list.map((x) => x.id));
        const saved = await api().invoke("tagging_tagger_add", { tagger: jobDraft(job, model, list) });
        list = saved.taggers;
        showList(saved);
        ready.push(model);
        names.push(list.find((x) => !before.has(x.id))?.name ?? w.job[job].label);
      } catch (e) {
        refused = toAppError(e).message;
      }
    }
    setSettingUp([]);
    if (ready.length > 0) {
      focusNext.current = "#ow-taggers-title";
      await go(w.added(together(names)), ready);
    }
    if (refused !== null) setActionError(refused);
  };

  /** Use in Change model: the card takes the model, or the tagger is saved with it and tags again. */
  const use = async (c: Choice) => {
    if (choosing === null) return;
    const { job, tagger } = choosing;
    closeChoice();
    if (tagger === null) {
      setPicked((p) => ({ ...p, [job]: c.key }));
      return;
    }
    if (c.model !== null && c.model.id === tagger.model_id) return;
    setDone(null);
    await act(async () => {
      const model = await modelOf(c);
      showList(await api().invoke("tagging_tagger_update", { id: tagger.id, tagger: changedModel(tagger, model) }));
      await go(w.changed(tagger.name, c.label), [model]);
    });
  };

  const closeChoice = () => {
    if (choosing === null) return;
    focusNext.current =
      choosing.tagger === null ? `[data-change="${choosing.job}"]` : `[data-tagger="${choosing.tagger.id}"] [aria-haspopup=menu]`;
    setChoosing(null);
  };

  const download = ({ model, tag }: Confirming) => {
    setConfirming(null);
    void act(async () => {
      await downloadModels([model.id]);
      if (tag) await tagOpenAlbum();
    }, false);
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
    if (added.state !== "ok") download({ model: added, tag: false });
    return added;
  };

  // Rust keeps the last failure only; the queue keeps each model's.
  const errors = [...new Set([actionError, ...Object.values(queue.failed), state.error])].filter((e): e is string => e !== null);
  // A model downloading shows here too, so a download no tagger uses yet can be followed and cancelled.
  const onDisk = state.models.filter((m) => m.state !== "absent" || state.downloading?.model === m.id);
  const open = JOBS.filter((job) => !hasJob(job, taggers, state.models));
  const offerBoth = RECOMMENDED.every((job) => open.includes(job));
  const cancelRunning = () => void act(cancelDownload);
  const strip = (tag: boolean) =>
    confirming !== null &&
    confirming.tag === tag && (
      <ConfirmStrip
        question={t.confirm(confirming.model.label, modelSize(confirming.model.bytes))}
        licence={<LicenceNote licence={confirming.model.licence} repo={confirming.model.repo} />}
        confirm={t.download}
        onCancel={() => setConfirming(null)}
        onConfirm={() => download(confirming)}
      />
    );

  return (
    <div ref={page} className="ow-tagging-settings ow-jobs">
      {taggers.length === 0 && (
        <h3 className="ow-jobs__title" id="ow-jobs-title">
          {w.title}
        </h3>
      )}
      {choosing !== null && (
        <Dialog open title={w.choose.title(choosing.tagger?.name ?? w.job[choosing.job].label)} size="wide" onClose={closeChoice}>
          <ChooseModel
            job={choosing.job}
            name={choosing.tagger?.name ?? w.job[choosing.job].label}
            choices={choicesFor(choosing.job, state.models)}
            current={choosing.tagger === null ? (choiceFor(choosing.job)?.key ?? null) : choosing.tagger.model_id}
            existing={choosing.tagger !== null}
            photos={photos}
            onUse={(c) => void use(c)}
            onCancel={closeChoice}
            onAdded={(m) => {
              setState((s) => (s === null ? s : { ...s, models: [...s.models.filter((x) => x.id !== m.id), m] }));
              void read();
            }}
          />
        </Dialog>
      )}
      <p className="ow-settings__note">{t.intro}</p>
      <p role="status" className="ow-jobs__done">
        {advanced ? null : done}
      </p>
      {taggers.length > 0 && (
        <section className="ow-tagging-settings__part" aria-labelledby="ow-taggers-title">
          <h4 id="ow-taggers-title" tabIndex={-1} className="ow-settings__subheading">
            {w.yours}
          </h4>
          <AlbumProgress onStart={() => void act(tagOpenAlbum, false)} />
          <ul className="ow-jobs__cards" aria-labelledby="ow-taggers-title">
            {taggers.map((x, i) => {
              const job = jobOf(x, state.models);
              const model = x.model_id;
              return (
                <TaggerRow
                  key={x.id}
                  tagger={x}
                  index={i}
                  state={state}
                  onAsk={(m) => setConfirming({ model: m, tag: true })}
                  onCancelDownload={cancelRunning}
                  onUnqueue={model !== null && queue.waiting.includes(model) ? () => unqueue(model) : undefined}
                  onChangeModel={
                    job === null
                      ? undefined
                      : () => {
                          setDone(null);
                          setChoosing({ job, tagger: x });
                        }
                  }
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
                    // The heading of the jobs that stay, else the first job that can be added.
                    focusNext.current = taggers.length > 1 ? "#ow-taggers-title" : "[data-jobs] .ow-button";
                    setDone(null);
                    void change(() => api().invoke("tagging_tagger_remove", { id: x.id }));
                  }}
                />
              );
            })}
          </ul>
          {strip(true)}
        </section>
      )}
      {offerBoth && (
        <SetUpRecommended models={state.models} photos={photos} busy={settingUp.length > 1} onSetUp={() => void setUp(RECOMMENDED, true)} />
      )}
      {open.length > 0 && (
        <section className="ow-tagging-settings__part" aria-labelledby="ow-jobs-list-title">
          <h4 id="ow-jobs-list-title" className="ow-settings__subheading">
            {taggers.length === 0 ? w.list : w.another}
          </h4>
          <p className="ow-settings__note">{album === null ? w.getNoteNoAlbum : canTag ? w.getNote : w.getNoteViewOnly}</p>
          <ul className="ow-jobs__cards" data-jobs aria-labelledby="ow-jobs-list-title">
            {open.map((job) => {
              const choice = choiceFor(job);
              return choice === undefined ? null : (
                <JobCard
                  key={job}
                  job={job}
                  recommended={RECOMMENDED.includes(job)}
                  choice={choice}
                  photos={photos}
                  busy={settingUp.includes(job)}
                  onGet={() => void setUp([job])}
                  onChange={() => {
                    setDone(null);
                    setChoosing({ job, tagger: null });
                  }}
                />
              );
            })}
          </ul>
          <p className="ow-settings__note">{w.estimateNote}</p>
        </section>
      )}
      {!advanced && errors.map((e) => (
        <p key={e} className="ow-tagging-settings__error" role="alert">
          {e}
        </p>
      ))}
      <section className="ow-tagging-settings__part" aria-label={w.advanced}>
        <Button onClick={() => setAdvanced(true)}>{w.advanced}</Button>
        {advanced && (
          <Dialog open title={w.advanced} size="wide" onClose={() => {
            setAdding(false);
            setAdvanced(false);
          }}>
            <div className="ow-tagging-settings">
              <p role="status">{done}</p>
              {errors.map((e) => <p key={e} className="ow-tagging-settings__error" role="alert">{e}</p>)}
              {adding && (
                <Dialog open title={program ? t.addModel.program : t.addModel.open} size="wide" dirty onClose={() => setAdding(false)}>
                  {program ? (
                    <AddTagger
                      state={state}
                      onAddModel={addModel}
                      onModelsChanged={() => void read()}
                      onAdded={(list) => {
                        showList(list);
                        setAdding(false);
                      }}
                      onClose={() => setAdding(false)}
                    />
                  ) : (
                    <AddModel
                      state={state}
                      onAdded={(list) => {
                        showList(list);
                        setAdding(false);
                        setDone(t.addModel.added(list.taggers.at(-1)?.name ?? ""));
                        void read();
                      }}
                      onClose={() => setAdding(false)}
                    />
                  )}
                </Dialog>
              )}
              <div data-add-tagger className="ow-tagging-settings__actions">
                <Button onClick={() => { setActionError(null); setProgram(false); setAdding(true); }}>{t.addModel.open}</Button>
                <Button onClick={() => { setActionError(null); setProgram(true); setAdding(true); }}>{t.addModel.program}</Button>
              </div>
              <MeaningChoice state={state} onChange={(id) => void change(() => api().invoke("tagging_tagger_meaning", { id }))} />
              {onDisk.length > 0 && (
                <section className="ow-tagging-settings__part" aria-labelledby="ow-tagging-models-title">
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
                              {t.jobs.size(modelSize(m.bytes))}
                              {" · "}
                              <LicenceNote licence={m.licence} repo={m.repo} />
                              {" · "}
                              <span>{users.length > 0 ? t.models.usedBy(users.map((x) => x.name).join(", ")) : t.models.unused}</span>
                            </span>
                          </span>
                          <div className="ow-tagging-settings__actions">
                            <ModelActions
                              model={m}
                              state={state}
                              notWorking={users.some((x) => state.not_working.includes(x.id))}
                              removable
                              onAsk={() => setConfirming({ model: m, tag: false })}
                              onCancel={cancelRunning}
                              onRemove={() => setRemoving(m)}
                            />
                          </div>
                        </li>
                      );
                    })}
                  </ul>
                </section>
              )}
              {strip(false)}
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
                    unqueue(m.id);
                    void act(() => api().invoke("tagging_remove", { model: m.id }));
                  }}
                />
              )}
            </div>
          </Dialog>
        )}
      </section>
    </div>
  );
}

/** "Tags and Descriptions". */
function together(names: readonly string[]): string {
  return names.length === 0 ? "" : names.reduce((a, b) => t.jobs.setUp.and(a, b));
}

interface SetUpRecommendedProps {
  models: readonly ModelInfo[];
  photos: number | null;
  busy: boolean;
  onSetUp: () => void;
}

/** One button for someone who does not want to choose: the recommended jobs with their recommended models. */
function SetUpRecommended({ models, photos, busy, onSetUp }: SetUpRecommendedProps) {
  const w = t.jobs.setUp;
  const picks = RECOMMENDED.flatMap((job) => {
    const choice = recommendedFor(job, models);
    return choice === undefined ? [] : [{ job, choice }];
  });
  const names = together(picks.map((p) => t.jobs.job[p.job].label));
  const bytes = picks.reduce((sum, p) => sum + (toDownload(p.choice) ? p.choice.bytes - (p.choice.model?.bytes_present ?? 0) : 0), 0);
  return (
    <section className="ow-jobs__card ow-jobs__card--recommended" aria-labelledby="ow-jobs-recommended">
      <div className="ow-jobs__foot">
        <div>
          <h4 id="ow-jobs-recommended" className="ow-settings__subheading">
            {w.title}
          </h4>
          <p>{bytes > 0 ? w.note(names, modelSize(bytes)) : w.noteReady(names)}</p>
          {picks.map(({ job, choice }) => (
            <p key={job} className="ow-settings__note">
              <span>{w.model(t.jobs.job[job].label, choice.label)}</span>
              {" · "}
              <Facts choice={choice} photos={photos} />
            </p>
          ))}
        </div>
        <Button kind="primary" busy={busy} onClick={onSetUp}>
          {w.button}
        </Button>
      </div>
    </section>
  );
}

/** How far tagging the open album is, as the tagging bar's description says it; that bar is behind the dialog. */
function AlbumProgress({ onStart }: { onStart: () => void }) {
  const w = t.jobs.status;
  const album = useAlbumStore((s) => s.status);
  const p = useTaggingStore((s) => s.progress);
  const models = useTaggingStore((s) => s.models);
  const since = useTaggingStore((s) => s.since);
  if (album === null || p === null || (p.total === 0 && p.problem === null)) return null;
  const seen = p.done + p.failed;
  const finished = p.problem === null && !p.runtime_missing && p.not_working.length === 0 && seen === p.total && p.failed === 0;
  const waits = p.problem === null && !p.running && !p.started && !p.paused && seen < p.total && album.view_only === null;
  return (
    <div className="ow-jobs__progress">
      <p className="ow-settings__note">{finished ? w.finished(p.total) : taggingAbout(p, models, since)}</p>
      {waits && (
        <Button size="sm" onClick={onStart}>
          {w.start}
        </Button>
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
