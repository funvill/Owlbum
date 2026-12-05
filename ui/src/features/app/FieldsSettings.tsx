// Settings → Photo info: the album's list of photo info fields
// (docs/02-data.md, "Photo info fields"; issue 311). Title, Notes and Place
// name can be turned off; the owner's own fields are added, changed, moved
// and deleted here. The list is the open album's, so every change goes to
// `album_fields_set` and nothing can change in a view-only album.

import { useEffect, useRef, useState } from "react";
import { api, toAppError } from "../../api";
import type { Field } from "../../api/bindings/Field";
import type { FieldKind } from "../../api/bindings/FieldKind";
import type { FieldSection } from "../../api/bindings/FieldSection";
import type { SidecarStatus } from "../../api/bindings/SidecarStatus";
import { Button, Checkbox, IconButton, SelectField, TextArea, TextField } from "../../controls";
import { fieldsText as t } from "../../text/app";
import { useAlbumStore, viewOnlyReason } from "../album";
import { ConfirmStrip } from "./TaggingModels";
import "./TaggingSettings.css";

/** The most fields of your own, the longest name, and the most choices (Rust checks the same). */
export const MAX_FIELDS = 30;
export const MAX_FIELD_NAME_CHARS = 40;
export const MAX_CHOICES = 50;

/** How often the count of `.xmp` files still to write is read while there are some. */
export const SIDECAR_POLL_MS = 2000;

const KINDS: readonly FieldKind[] = ["short", "long", "one", "many"];
const SECTIONS: readonly FieldSection[] = ["notes", "place"];

/** A field's name as shown: the program's words for a built-in one. */
export function fieldName(f: Field): string {
  if (!f.builtin) return f.name;
  return f.id === "title" ? t.title : f.id === "notes" ? t.notes : t.placeName;
}

/** The choices typed one per line: trimmed, blank lines and repeats (ignoring case) dropped. */
export function choicesOf(text: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const line of text.split("\n")) {
    const c = line.trim().replace(/\s+/g, " ");
    if (c === "" || seen.has(c.toLowerCase())) continue;
    seen.add(c.toLowerCase());
    out.push(c);
  }
  return out;
}

interface Draft {
  /** Empty for a field to add. */
  id: string;
  name: string;
  kind: FieldKind;
  section: FieldSection;
  /** The metadata property its values are written to (`PROPERTIES`). */
  property: string;
  choices: string;
}

/**
 * The properties a field of the owner's can be written to when photos are
 * exported or a sidecar is kept: Rust's `fields::PROPERTIES`, Owlbum's own
 * first.
 */
export const PROPERTIES = [
  "owlbum",
  "title",
  "description",
  "keywords",
  "headline",
  "creator",
  "copyright",
  "location",
  "city",
  "state",
  "country",
] as const;

const isList = (kind: FieldKind) => kind === "one" || kind === "many";

function FieldForm({
  draft,
  error,
  onChange,
  onSave,
  onCancel,
}: {
  draft: Draft;
  error: string | null;
  onChange: (d: Draft) => void;
  onSave: () => void;
  onCancel: () => void;
}) {
  const adding = draft.id === "";
  return (
    <form
      className="ow-tagging-settings__part ow-fields__form"
      aria-label={adding ? t.addTitle : t.changeTitle(draft.name)}
      onSubmit={(e) => {
        e.preventDefault();
        onSave();
      }}
    >
      <TextField
        label={t.name}
        value={draft.name}
        maxLength={MAX_FIELD_NAME_CHARS}
        autoFocus
        onChange={(name) => onChange({ ...draft, name })}
      />
      {adding && (
        <SelectField
          label={t.kind}
          value={draft.kind}
          options={KINDS.map((k) => ({ value: k, label: t.kinds[k] }))}
          onChange={(k) => onChange({ ...draft, kind: KINDS.find((x) => x === k) ?? "short" })}
        />
      )}
      <SelectField
        label={t.section}
        value={draft.section}
        options={SECTIONS.map((s) => ({ value: s, label: t.sections[s] }))}
        onChange={(s) => onChange({ ...draft, section: s === "place" ? "place" : "notes" })}
      />
      <SelectField
        label={t.property}
        value={draft.property}
        options={PROPERTIES.map((p) => ({ value: p, label: t.properties[p] ?? p }))}
        onChange={(property) => onChange({ ...draft, property })}
      />
      <p className="ow-settings__note">{t.propertyHelp}</p>
      {isList(draft.kind) && (
        <TextArea label={t.choices} value={draft.choices} onChange={(choices) => onChange({ ...draft, choices })} />
      )}
      {adding && <p className="ow-settings__note">{t.kindNote}</p>}
      {error !== null && (
        <p className="ow-tagging-settings__error" role="alert">
          {error}
        </p>
      )}
      <div className="ow-tagging-settings__actions">
        <Button type="submit" kind="primary">
          {adding ? t.add : t.save}
        </Button>
        <Button onClick={onCancel}>{t.cancel}</Button>
      </div>
    </form>
  );
}

/** The Photo info tab of Settings. */
export function FieldsSettings() {
  const status = useAlbumStore((s) => s.status);
  const [fields, setFields] = useState<Field[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const [sidecars, setSidecars] = useState<SidecarStatus | null>(null);
  const said = useRef<HTMLParagraphElement>(null);
  const open = status !== null;

  useEffect(() => {
    if (!open) return;
    let gone = false;
    api()
      .invoke("album_fields")
      .then((f) => {
        if (!gone) setFields(f);
      })
      .catch((e: unknown) => {
        if (!gone) setError(toAppError(e).message);
      });
    api()
      .invoke("album_sidecars")
      .then((s) => {
        if (!gone) setSidecars(s);
      })
      .catch(() => undefined);
    return () => {
      gone = true;
    };
  }, [open]);

  // While files are still being written the count is read again, so the
  // line under the checkbox counts down.
  const waiting = sidecars !== null && sidecars.enabled && sidecars.waiting > 0;
  useEffect(() => {
    if (!open || !waiting) return;
    const timer = window.setInterval(() => {
      api()
        .invoke("album_sidecars")
        .then(setSidecars)
        .catch(() => undefined);
    }, SIDECAR_POLL_MS);
    return () => window.clearInterval(timer);
  }, [open, waiting]);

  if (!open) return <p className="ow-settings__note">{t.noAlbum}</p>;
  if (fields === null) return error === null ? null : <p className="ow-tagging-settings__error">{error}</p>;

  const off = viewOnlyReason(status) ?? undefined;
  const own = fields.filter((f) => !f.builtin).length;

  /** Sends `next`; true when it was stored. `inForm` shows a failure in the open form. */
  const send = async (next: Field[], inForm = false): Promise<boolean> => {
    try {
      const changed = await api().invoke("album_fields_set", { fields: next });
      setFields(changed.fields);
      setError(null);
      setFormError(null);
      return true;
    } catch (e) {
      const message = toAppError(e).message;
      if (inForm) setFormError(message);
      else setError(message);
      return false;
    }
  };

  const keepSidecars = (enabled: boolean) => {
    api()
      .invoke("album_sidecars_set", { enabled })
      .then((s) => {
        setSidecars(s);
        setError(null);
      })
      .catch((e: unknown) => setError(toAppError(e).message));
  };

  const move = (i: number, by: -1 | 1) => {
    const next = [...fields];
    const [f] = next.splice(i, 1);
    if (f === undefined) return;
    next.splice(i + by, 0, f);
    void send(next);
  };

  const saveDraft = () => {
    if (draft === null) return;
    const name = draft.name.trim().replace(/\s+/g, " ");
    if (name === "") {
      setFormError(t.needName);
      return;
    }
    const choices = isList(draft.kind) ? choicesOf(draft.choices) : [];
    if (isList(draft.kind) && choices.length === 0) {
      setFormError(t.needChoices);
      return;
    }
    const next: Field[] =
      draft.id === ""
        ? [
            ...fields,
            {
              id: "",
              name,
              kind: draft.kind,
              section: draft.section,
              enabled: true,
              property: draft.property,
              choices,
              builtin: false,
              used: 0,
            },
          ]
        : fields.map((f) => (f.id === draft.id ? { ...f, name, section: draft.section, property: draft.property, choices } : f));
    void send(next, true).then((ok) => {
      if (ok) setDraft(null);
    });
  };

  const startAdd = () => {
    setFormError(null);
    setRemoving(null);
    setDraft({ id: "", name: "", kind: "short", section: "notes", property: "owlbum", choices: "" });
  };

  return (
    <div className="ow-tagging-settings">
      <p className="ow-settings__note">{t.intro}</p>
      <ul className="ow-fields__list" aria-label={t.list}>
        {fields.map((f, i) => {
          const name = fieldName(f);
          return (
            <li key={f.id} className="ow-tagging-settings__part">
              <div className="ow-tagging-settings__row">
                <Checkbox
                  label={name}
                  description={t.about(t.kinds[f.kind], t.sections[f.section], f.used, f.builtin, t.writtenAs(f.property))}
                  checked={f.enabled}
                  disabled={off !== undefined}
                  onChange={(on) => void send(fields.map((x) => (x.id === f.id ? { ...x, enabled: on } : x)))}
                />
                <div className="ow-tagging-settings__actions">
                  <IconButton
                    icon="arrow-up"
                    label={t.moveUp(name)}
                    disabledReason={off ?? (i === 0 ? t.atTop : undefined)}
                    onClick={() => move(i, -1)}
                  />
                  <IconButton
                    icon="arrow-down"
                    label={t.moveDown(name)}
                    disabledReason={off ?? (i === fields.length - 1 ? t.atBottom : undefined)}
                    onClick={() => move(i, 1)}
                  />
                  {!f.builtin && (
                    <>
                      <IconButton
                        icon="pencil"
                        label={t.change(name)}
                        disabledReason={off}
                        onClick={() => {
                          setFormError(null);
                          setRemoving(null);
                          setDraft({ id: f.id, name: f.name, kind: f.kind, section: f.section, property: f.property, choices: f.choices.join("\n") });
                        }}
                      />
                      <IconButton
                        icon="trash"
                        label={t.remove(name)}
                        disabledReason={off}
                        onClick={() => {
                          setDraft(null);
                          setRemoving(f.id);
                        }}
                      />
                    </>
                  )}
                </div>
              </div>
              {draft !== null && draft.id === f.id && (
                <FieldForm
                  draft={draft}
                  error={formError}
                  onChange={setDraft}
                  onSave={saveDraft}
                  onCancel={() => setDraft(null)}
                />
              )}
              {removing === f.id && (
                <ConfirmStrip
                  question={t.confirmRemove(name, f.used)}
                  confirm={t.removeConfirm}
                  danger
                  onCancel={() => setRemoving(null)}
                  onConfirm={() => {
                    setRemoving(null);
                    void send(fields.filter((x) => x.id !== f.id));
                  }}
                />
              )}
            </li>
          );
        })}
      </ul>
      {error !== null && (
        <p ref={said} className="ow-tagging-settings__error" role="alert">
          {error}
        </p>
      )}
      {draft !== null && draft.id === "" ? (
        <FieldForm draft={draft} error={formError} onChange={setDraft} onSave={saveDraft} onCancel={() => setDraft(null)} />
      ) : (
        <div>
          <Button icon="plus" disabledReason={off ?? (own >= MAX_FIELDS ? t.full(MAX_FIELDS) : undefined)} onClick={startAdd}>
            {t.addButton}
          </Button>
        </div>
      )}
      {sidecars !== null && (
        <div className="ow-tagging-settings__part">
          <Checkbox
            label={t.sidecars}
            description={off ?? (waiting ? t.sidecarsWaiting(sidecars.waiting) : t.sidecarsHelp)}
            disabled={off !== undefined}
            checked={sidecars.enabled}
            onChange={keepSidecars}
          />
        </div>
      )}
    </div>
  );
}
