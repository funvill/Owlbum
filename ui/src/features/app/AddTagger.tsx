import { useEffect, useId, useRef, useState } from "react";
import { api, toAppError } from "../../api";
import type { HfModel } from "../../api/bindings/HfModel";
import type { Method } from "../../api/bindings/Method";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import type { ModelsState } from "../../api/bindings/ModelsState";
import type { Tagger } from "../../api/bindings/Tagger";
import type { TaggerList } from "../../api/bindings/TaggerList";
import type { WordList } from "../../api/bindings/WordList";
import { Button, Checkbox, RadioGroup, SelectField, TextArea, TextField } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import { LicenceNote } from "./LicenceNote";
import { ProgramTest } from "./ProgramTest";
import { ModelSearch } from "./TaggingModels";
import {
  METHODS,
  TEMPLATES,
  draftOf,
  formFor,
  formOf,
  formProblems,
  listsFor,
  modelSize,
  modelsOf,
  withMethod,
  withModel,
  type FormProblems,
  type ProgramForm,
  type TaggerForm,
  type TemplateId,
} from "./taggers";

interface AddTaggerProps {
  state: ModelsState;
  /** Adds a model found on Hugging Face and starts its download; null when it could not be added. */
  onAddModel: (m: HfModel) => Promise<ModelInfo | null>;
  /** A model was added from a folder on this computer (issue 310): the models are read again. */
  onModelsChanged?: () => void;
  /** The tagger was added, or saved: the list as Owlbum saved it. */
  onAdded: (list: TaggerList) => void;
  onClose: () => void;
  /** Edit…: the tagger to change (issue 294). The form opens at its second step with the tagger's values, and saves through `tagging_tagger_update`, so the tagger keeps its id. */
  editing?: Tagger;
}

/** The problems with one field left out. */
function without<K extends string>(problems: Partial<Record<K, string>>, field: K): Partial<Record<K, string>> {
  const rest = { ...problems };
  delete rest[field];
  return rest;
}

/** The fields a refusal of `tagging_tagger_add` can name (`details.field`). */
type Field = keyof FormProblems | "words" | "method";

/**
 * Add tagger…: pick a template (Description, Objects, Keywords, Species, Birds,
 * Your own words, Local program or Blank), then set the name, method, model
 * and options (issue 284). A Local program has a command or an address in
 * place of a model, and "Test on this photo" (issue 286). The model comes from the catalogue or from the Hugging Face
 * search. Owlbum checks the tagger; a refusal shows under its field.
 */
export function AddTagger({ state, onAddModel, onModelsChanged, onAdded, onClose, editing }: AddTaggerProps) {
  const w = t.add;
  const titleId = useId();
  const box = useRef<HTMLElement>(null);
  const [template, setTemplate] = useState<TemplateId>("description");
  const [form, setForm] = useState<TaggerForm | null>(editing === undefined ? null : formOf(editing));
  /** The other taggers: a name must differ from theirs. */
  const others = editing === undefined ? state.taggers.taggers : state.taggers.taggers.filter((x) => x.id !== editing.id);
  const [problems, setProblems] = useState<Partial<Record<Field, string>>>({});
  const [general, setGeneral] = useState<string | null>(null);
  const [finding, setFinding] = useState(false);
  const [templateUsed, setTemplateUsed] = useState<TemplateId | null>(null);
  const [saving, setSaving] = useState(false);
  /** A model added from this computer (issue 310), shown until the models are read again. */
  const [addedHere, setAddedHere] = useState<ModelInfo[]>([]);
  const [addingFolder, setAddingFolder] = useState(false);
  const models = [...state.models.filter((m) => !addedHere.some((a) => a.id === m.id)), ...addedHere];
  const step = form === null ? "template" : "details";
  /** Counts refused saves: after each, the first field with a problem gets the focus. */
  const [refusals, setRefusals] = useState(0);

  useEffect(() => {
    if (refusals > 0) box.current?.querySelector<HTMLElement>("[aria-invalid=true]")?.focus();
  }, [refusals]);

  // Each step starts at its first control.
  useEffect(() => {
    box.current?.querySelector<HTMLElement>("input, select, textarea")?.focus();
  }, [step]);

  const next = () => {
    const f = formFor(template, state.models, state.taggers.taggers);
    setForm(f);
    setProblems({});
    setGeneral(null);
    setFinding(template === "species" && f.model === "");
    setTemplateUsed(template);
  };

  const change = (f: TaggerForm, field?: Field) => {
    setForm(f);
    if (field !== undefined) setProblems((p) => without(p, field));
  };

  const submit = async () => {
    if (form === null || saving) return;
    const found = formProblems(form, others);
    setProblems(found);
    setGeneral(null);
    if (Object.keys(found).length > 0) {
      setRefusals((n) => n + 1);
      return;
    }
    setSaving(true);
    try {
      const list =
        editing === undefined
          ? await api().invoke("tagging_tagger_add", { tagger: draftOf(form) })
          : await api().invoke("tagging_tagger_update", { id: editing.id, tagger: draftOf(form) });
      onAdded(list);
    } catch (e) {
      const err = toAppError(e);
      const details = err.details;
      const field =
        details !== null && typeof details === "object" && !Array.isArray(details) && typeof details.field === "string"
          ? (details.field as Field)
          : null;
      if (field !== null && field !== "method") setProblems({ [field]: err.message });
      else setGeneral(err.message);
      setSaving(false);
      setRefusals((n) => n + 1);
    }
  };

  const addModel = async (found: HfModel) => {
    const added = await onAddModel(found);
    if (added === null) return false;
    setForm((f) => (f === null ? f : withModel({ ...f, method: added.method }, added.id, [...state.models, added])));
    setProblems((p) => without(p, "model"));
    return true;
  };

  /** Add from this computer (issue 310): the folder picker, then the model is checked, copied and chosen. */
  const addFolder = async () => {
    if (addingFolder) return;
    setAddingFolder(true);
    setGeneral(null);
    try {
      const added = await api().invoke("tagging_custom_add_folder");
      if (added !== null) {
        setAddedHere((list) => [...list.filter((m) => m.id !== added.id), added]);
        setForm((f) => (f === null ? f : withModel({ ...f, method: added.method }, added.id, [...models, added])));
        setProblems((p) => without(p, "model"));
        onModelsChanged?.();
      }
    } catch (e) {
      setProblems((p) => ({ ...p, model: toAppError(e).message }));
    } finally {
      setAddingFolder(false);
    }
  };

  const err = (field: Field) => (problems[field] !== undefined ? { error: problems[field] } : {});
  const local = form?.method === "local_program";

  /** The draft to test, after the page's own checks of the program's fields. */
  const testDraft = () => {
    if (form === null) return null;
    const found = formProblems(form, []);
    const own = { ...(found.program !== undefined ? { program: found.program } : {}), ...(found.time_limit !== undefined ? { time_limit: found.time_limit } : {}) };
    setProblems((p) => {
      const rest = { ...p };
      delete rest.program;
      delete rest.time_limit;
      return { ...rest, ...own };
    });
    return Object.keys(own).length > 0 ? null : draftOf(form);
  };

  return (
    <section ref={box} className="ow-tagging-settings__add" aria-labelledby={titleId}>
      <h4 id={titleId} className="ow-settings__subheading">
        {editing === undefined ? w.title : t.editTitle(editing.name)}
      </h4>
      {form === null ? (
        <form
          className="ow-tagging-settings__add-form"
          onSubmit={(e) => {
            e.preventDefault();
            next();
          }}
        >
          <RadioGroup
            label={w.templates}
            value={template}
            options={TEMPLATES.map((id) => ({ value: id, label: w.template[id].label, description: w.template[id].note }))}
            onChange={(v) => setTemplate(v as TemplateId)}
          />
          <div className="ow-tagging-settings__add-buttons">
            <Button onClick={onClose}>{w.cancel}</Button>
            <Button kind="primary" type="submit">
              {w.next}
            </Button>
          </div>
        </form>
      ) : (
        <form
          className="ow-tagging-settings__add-form"
          noValidate
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <TextField label={w.name} value={form.name} maxLength={60} onChange={(v) => change({ ...form, name: v }, "name")} {...err("name")} />
          <SelectField
            label={w.method}
            value={form.method}
            options={METHODS.map((m) => ({ value: m, label: t.methods[m] }))}
            onChange={(v) => change(withMethod(form, v as Method, models), "model")}
          />
          <p className="ow-settings__note">{t.methodNotes[form.method]}</p>
          {local ? (
            <ProgramFields form={form} onChange={change} problems={problems} />
          ) : (
            <ModelChoice
              form={form}
              models={models}
              onChange={(id) => change(withModel(form, id, models), "model")}
              error={problems.model}
            />
          )}
          {templateUsed === "birds" && form.method === "classify" && (
            <div className="ow-tagging-settings__birds">
              <p className="ow-settings__note">{w.birdsNote}</p>
              <Button size="sm" onClick={() => void api().invoke("app_open_manual")}>
                {w.openManual}
              </Button>
            </div>
          )}
          {form.method !== "describe" && !local && (
            <div className="ow-tagging-settings__find">
              <Button size="sm" aria-expanded={finding} onClick={() => setFinding((v) => !v)}>
                {finding ? w.hideFind : w.findModel}
              </Button>
              {form.method === "classify" && (
                <Button size="sm" busy={addingFolder} onClick={() => void addFolder()}>
                  {w.addFolder}
                </Button>
              )}
            </div>
          )}
          {form.method === "classify" && <p className="ow-settings__note">{w.addFolderNote}</p>}
          {finding && form.method !== "describe" && !local && <ModelSearch onAdd={addModel} />}
          {form.method === "classify" && (
            <Checkbox label={w.lookCloser} description={w.lookCloserNote} checked={form.closer} onChange={(v) => change({ ...form, closer: v })} />
          )}
          {form.method === "match_words" && (
            <WordsChoice form={form} models={models} onChange={(f) => change(f, "words")} error={problems.words} />
          )}
          {form.method !== "describe" && (
            <div className="ow-tagging-settings__numbers">
              <TextField
                label={w.threshold}
                type="number"
                inputMode="decimal"
                min={0}
                max={1}
                step={0.01}
                value={form.threshold}
                onChange={(v) => change({ ...form, threshold: v }, "threshold")}
                {...err("threshold")}
              />
              <TextField
                label={w.maxLabels}
                type="number"
                inputMode="numeric"
                min={1}
                max={100}
                step={1}
                value={form.maxLabels}
                onChange={(v) => change({ ...form, maxLabels: v }, "max_labels")}
                {...err("max_labels")}
              />
            </div>
          )}
          {local && <ProgramTest draft={testDraft} />}
          {general !== null && (
            <p className="ow-tagging-settings__error" role="alert">
              {general}
            </p>
          )}
          <div className="ow-tagging-settings__add-buttons">
            {editing === undefined && (
              <Button
                onClick={() => {
                  setForm(null);
                  setFinding(false);
                }}
              >
                {w.back}
              </Button>
            )}
            <Button onClick={onClose}>{w.cancel}</Button>
            <Button kind="primary" type="submit" busy={saving}>
              {editing === undefined ? w.submit : t.save}
            </Button>
          </div>
        </form>
      )}
    </section>
  );
}

interface ProgramFieldsProps {
  form: TaggerForm;
  onChange: (f: TaggerForm, field?: Field) => void;
  problems: Partial<Record<Field, string>>;
}

/** A Local program's command or address, and its time limit (issue 286). */
function ProgramFields({ form, onChange, problems }: ProgramFieldsProps) {
  const w = t.program;
  const err = (field: Field) => (problems[field] !== undefined ? { error: problems[field] } : {});
  return (
    <>
      <SelectField
        label={w.form}
        value={form.form}
        options={(["command", "endpoint"] as const).map((f) => ({ value: f, label: w.forms[f] }))}
        onChange={(v) => onChange({ ...form, form: v as ProgramForm }, "program")}
      />
      {form.form === "command" ? (
        <>
          <TextField label={w.command} value={form.command} onChange={(v) => onChange({ ...form, command: v }, "program")} {...err("program")} />
          <p className="ow-settings__note">{w.commandNote}</p>
          <TextArea label={w.args} value={form.args} onChange={(v) => onChange({ ...form, args: v }, "program")} />
          <p className="ow-settings__note">{w.argsNote}</p>
        </>
      ) : (
        <>
          <TextField
            label={w.url}
            value={form.url}
            placeholder={w.urlPlaceholder}
            onChange={(v) => onChange({ ...form, url: v }, "program")}
            {...err("program")}
          />
          <p className="ow-settings__note">{w.urlNote}</p>
          <TextArea label={w.body} value={form.body} onChange={(v) => onChange({ ...form, body: v }, "program")} />
          <p className="ow-settings__note">{w.bodyNote}</p>
        </>
      )}
      <p className="ow-settings__note">{w.replyNote}</p>
      <TextField
        label={w.timeLimit}
        type="number"
        inputMode="numeric"
        min={1}
        max={600}
        step={1}
        value={form.timeLimit}
        onChange={(v) => onChange({ ...form, timeLimit: v }, "time_limit")}
        {...err("time_limit")}
      />
    </>
  );
}

interface ModelChoiceProps {
  form: TaggerForm;
  models: readonly ModelInfo[];
  onChange: (id: string) => void;
  error: string | undefined;
}

/** The models of the form's method, with "not downloaded yet" on those that are not installed. */
function ModelChoice({ form, models, onChange, error }: ModelChoiceProps) {
  const w = t.add;
  const options = modelsOf(models, form.method).map((m) => ({
    value: m.id,
    label: w.modelOption(m.label, modelSize(m.bytes), m.state === "ok" ? "" : w.notDownloaded),
  }));
  // The licence of the model chosen, downloaded or not (issue 329).
  const chosen = models.find((m) => m.id === form.model);
  return (
    <>
      <SelectField
        label={w.model}
        value={form.model}
        options={form.model === "" ? [{ value: "", label: w.chooseModel }, ...options] : options}
        onChange={onChange}
        {...(error !== undefined ? { error } : {})}
      />
      {chosen !== undefined && (
        <p className="ow-settings__note">
          <LicenceNote licence={chosen.licence} repo={chosen.repo} />
        </p>
      )}
    </>
  );
}

interface WordsChoiceProps {
  form: TaggerForm;
  models: readonly ModelInfo[];
  onChange: (f: TaggerForm) => void;
  error: string | undefined;
}

/** A Match words tagger's list, and the editor for own words. */
function WordsChoice({ form, models, onChange, error }: WordsChoiceProps) {
  const w = t.add;
  const lists = listsFor(models.find((m) => m.id === form.model));
  if (lists.length === 0) return null;
  const own = form.words === "own";
  return (
    <>
      {lists.length > 1 && (
        <SelectField
          label={w.words}
          value={form.words ?? lists[0] ?? "keywords"}
          options={lists.map((l) => ({ value: l, label: w.wordLists[l] }))}
          onChange={(v) => onChange({ ...form, words: v as WordList })}
          {...(error !== undefined && !own ? { error } : {})}
        />
      )}
      {form.words === "species" && lists[0] !== "species" && <p className="ow-settings__note">{w.speciesFirstRun}</p>}
      {error !== undefined && lists.length === 1 && !own && (
        <p className="ow-tagging-settings__error" role="alert">
          {error}
        </p>
      )}
      {own && (
        <TextArea
          label={w.ownWords}
          value={form.own}
          placeholder={w.ownPlaceholder}
          onChange={(v) => onChange({ ...form, own: v })}
          {...(error !== undefined ? { error } : {})}
        />
      )}
    </>
  );
}
