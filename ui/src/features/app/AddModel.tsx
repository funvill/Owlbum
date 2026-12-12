import { useEffect, useRef, useState } from "react";
import { api, toAppError } from "../../api";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { ModelPreview } from "../../api/bindings/ModelPreview";
import type { ModelsState } from "../../api/bindings/ModelsState";
import type { TaggerList } from "../../api/bindings/TaggerList";
import { Button, Checkbox, SelectField, TextArea, TextField } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import { useAlbumStore } from "../album/session";
import { Facts } from "./JobCard";
import { choicesFor, JOBS, needsDownload, type Choice } from "./jobs";
import { LicenceNote } from "./LicenceNote";
import { downloadModels } from "./modelQueue";
import { draftOf, formFor, formProblems, freeName, listsFor, modelSize, withModel, type TaggerForm } from "./taggers";

interface Props {
  state: ModelsState;
  onAdded: (list: TaggerList) => void;
  onClose: () => void;
}

/** Choose the model first, then name its output. Inspection has no install side effects. */
export function AddModel({ state, onAdded, onClose }: Props) {
  const w = t.addModel;
  const photos = useAlbumStore((s) => s.status?.photos ?? null);
  const [preview, setPreview] = useState<ModelPreview | null>(null);
  const [form, setForm] = useState<TaggerForm | null>(null);
  const [source, setSource] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [incompatible, setIncompatible] = useState(false);
  const [problems, setProblems] = useState<ReturnType<typeof formProblems>>({});
  const box = useRef<HTMLDivElement>(null);
  const [refusals, setRefusals] = useState(0);
  useEffect(() => {
    (box.current?.querySelector<HTMLElement>("[aria-invalid=true]") ?? box.current?.querySelector<HTMLInputElement>("input"))?.focus();
  }, [preview, refusals]);
  const offered = [...new Map(JOBS.flatMap((job) => choicesFor(job, state.models).map((c) => ({ ...c, job }))).map((c) => [c.key, c])).values()];
  const extra = state.models.filter((m) => !offered.some((c) => c.key === m.id));

  const select = (p: ModelPreview) => {
    setPreview(p);
    const model = p.model;
    const base = model.method === "detect" ? "objects" : model.method === "describe" ? "description" : model.method === "match_words" && model.words === "keywords" ? "keywords" : "species";
    const f = withModel(formFor(base, [model], state.taggers.taggers), model.id, [model]);
    setForm({ ...f, name: freeName(f.name, state.taggers.taggers) });
    setProblems({});
    setError(null);
  };

  const inspect = async (link: string) => {
    setIncompatible(true);
    setBusy(true);
    setError(null);
    try {
      select(await api().invoke("tagging_model_inspect", { source: link }));
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };

  const choose = (choice: Choice) => {
    if (choice.model !== null) select({ model: choice.model, revision: choice.revision ?? "", folder: null });
    else void inspect(`${choice.repo}/tree/${choice.revision ?? "main"}`);
  };

  const folder = async () => {
    setIncompatible(true);
    setBusy(true);
    setError(null);
    try {
      const p = await api().invoke("tagging_model_folder_inspect");
      if (p !== null) select(p);
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };

  const submit = async () => {
    if (form === null || preview === null || busy) return;
    const found = formProblems(form, state.taggers.taggers);
    setProblems(found);
    if (Object.keys(found).length > 0) {
      setRefusals((n) => n + 1);
      return;
    }
    setIncompatible(false);
    setBusy(true);
    setError(null);
    try {
      const selected = preview.model;
      const model = preview.folder !== null
        ? await api().invoke("tagging_model_folder_add", { folder: preview.folder, revision: preview.revision })
        : state.models.find((m) => m.id === selected.id)
          ?? await api().invoke("tagging_custom_add", { repo: selected.repo, revision: preview.revision });
      const list = await api().invoke("tagging_tagger_add", { tagger: draftOf({ ...form, model: model.id }) });
      if (needsDownload(model)) await downloadModels([model.id]);
      onAdded(list);
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };

  const card = (m: ModelInfo) => (
    <div key={m.id} className="ow-jobs__card">
      <strong>{m.label}</strong>
      <p className="ow-settings__note">{t.methods[m.method]} · {modelSize(m.bytes)} · {m.state === "ok" ? w.installed : t.add.notDownloaded}</p>
      <LicenceNote licence={m.licence} repo={m.repo} />
      <Button size="sm" busy={busy} aria-label={w.selected(m.label)} onClick={() => select({ model: m, revision: "", folder: null })}>{t.add.next}</Button>
    </div>
  );

  return <div ref={box} className="ow-tagging-settings">
    {preview === null || form === null ? <>
      <h3 className="ow-settings__subheading">{w.choose}</h3>
      <form className="ow-tagging-settings__add-form" onSubmit={(e) => { e.preventDefault(); void inspect(source); }}>
        <TextField label={w.link} value={source} onChange={setSource} />
        <p className="ow-settings__note">{w.linkNote}</p>
        <Button type="submit" busy={busy}>{w.check}</Button>
      </form>
      <div className="ow-tagging-settings__actions">
        <Button busy={busy} onClick={() => void folder()}>{t.add.addFolder}</Button>
        <Button onClick={onClose}>{t.cancel}</Button>
      </div>
      <div className="ow-jobs__cards" role="group" aria-label={w.suggested}>
        {offered.map((c) => <div key={c.key} className="ow-jobs__card">
          <div className="ow-jobs__head">
            <strong>{c.label}</strong>
            {c.recommended && <span className="ow-jobs__badge">{t.jobs.recommended}</span>}
          </div>
          <p>{t.jobs.job[c.job].note}</p>
          <p className="ow-settings__note">{c.note}</p>
          <div className="ow-jobs__foot">
            <span className="ow-settings__note"><Facts choice={c} photos={photos} /></span>
            <Button size="sm" busy={busy} aria-label={w.selected(c.label)} onClick={() => choose(c)}>{t.add.next}</Button>
          </div>
        </div>)}
        {extra.map(card)}
      </div>
    </> : <form className="ow-tagging-settings__add-form" noValidate onSubmit={(e) => { e.preventDefault(); void submit(); }}>
      <h3 className="ow-settings__subheading">{w.name}</h3>
      <strong>{preview.model.label}</strong>
      <TextField label={w.output} value={form.name} maxLength={60} onChange={(v) => setForm({ ...form, name: v })} {...(problems.name === undefined ? {} : { error: problems.name })} />
      <p>{w.detected(t.methods[form.method])}</p>
      <p className="ow-settings__note">{t.methodNotes[form.method]}</p>
      <LicenceNote licence={preview.model.licence} repo={preview.model.repo} />
      {form.method === "match_words" && <>
        <SelectField label={t.add.words} value={form.words ?? listsFor(preview.model)[0] ?? "keywords"}
          options={listsFor(preview.model).map((l) => ({ value: l, label: t.add.wordLists[l] }))}
          onChange={(v) => setForm({ ...form, words: v as TaggerForm["words"] })} />
        {form.words === "own" && <TextArea label={t.add.ownWords} value={form.own} onChange={(v) => setForm({ ...form, own: v })} />}
      </>}
      {form.method === "classify" && <Checkbox label={t.add.lookCloser} description={t.add.lookCloserNote} checked={form.closer} onChange={(v) => setForm({ ...form, closer: v })} />}
      {form.method !== "describe" && <div className="ow-tagging-settings__numbers">
        <TextField label={t.add.threshold} type="number" min={0} max={1} step={0.01} value={form.threshold}
          onChange={(v) => setForm({ ...form, threshold: v })} {...(problems.threshold === undefined ? {} : { error: problems.threshold })} />
        <TextField label={form.method === "detect" ? t.add.maxObjects : t.add.maxLabels} type="number" min={1} max={100} step={1} value={form.maxLabels}
          onChange={(v) => setForm({ ...form, maxLabels: v })} {...(problems.max_labels === undefined ? {} : { error: problems.max_labels })} />
      </div>}
      <p className="ow-settings__note">{w.noStart}</p>
      <div className="ow-tagging-settings__actions">
        <Button onClick={() => { setPreview(null); setForm(null); setError(null); }}>{t.add.back}</Button>
        <Button onClick={onClose}>{t.cancel}</Button>
        <Button type="submit" kind="primary" busy={busy}>
          {preview.folder !== null ? w.import(modelSize(preview.model.bytes)) : needsDownload(preview.model) ? w.download(modelSize(preview.model.bytes)) : w.install}
        </Button>
      </div>
    </form>}
    {error !== null && <div role="alert" className="ow-tagging-settings__error"><p>{error}</p>{incompatible && <p>{w.incompatible}</p>}</div>}
  </div>;
}
