// The typed-info fields of the details panel (docs/04-browsing.md, "How
// typed fields save"), one component per field group. The panel gives
// each the photo, its saver and, in a view-only album, the reason every
// field is disabled.
//
// Text is never lost: a draft is kept apart from the saved value and
// follows it only while it holds nothing unsaved, and a field that goes
// away (the panel moves to another photo, or closes) first saves a
// changed, valid value. A value on its way is remembered so it is not
// sent twice.

import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { api } from "../../../api";
import type { PersonCount } from "../../../api/bindings/PersonCount";
import type { PhotoDetail } from "../../../api/bindings/PhotoDetail";
import type { Field } from "../../../api/bindings/Field";
import type { InfoPatch } from "../../../api/bindings/InfoPatch";
import { Checkbox, Chip, IconButton, MenuButton, Tooltip } from "../../../controls";
import { useGridStore } from "../../grid";
import { fieldsIn } from "../albumFields";
import { Icon } from "../../../icons";
import { detailsText as t } from "../../../text/details";
import {
  addNames,
  boxesFor,
  cleanText,
  dateOutcome,
  parseDate,
  locationOutcome,
  shownDate,
  splitAtCommas,
  suggestionsFor,
  MAX_NAME_CHARS,
} from "./rules";
import type { FieldKey, InfoSaver } from "./save";

export { useInfoSaver, sendInfo, SAVED_MS } from "./save";

export interface TypedProps {
  detail: PhotoDetail;
  /** Set in a view-only album: the reason every field is disabled. */
  disabledReason: string | null;
  saver: InfoSaver;
}

/** Runs the latest `fn` when the component goes away. */
function useOnLeave(fn: () => void) {
  const latest = useRef(fn);
  useEffect(() => {
    latest.current = fn;
  });
  useEffect(() => () => latest.current(), []);
}

/**
 * The value last sent, so the same value is not sent twice (a blur right
 * after Enter, or after leaving). Forgotten when the saved value changes
 * or a save fails.
 */
function useSent<T>(savedKey: string) {
  const sent = useRef<{ value: T } | null>(null);
  useEffect(() => {
    sent.current = null;
  }, [savedKey]);
  return {
    /** False when `value` was already sent; otherwise remembers it as sent. */
    once: (value: T) => {
      if (sent.current !== null && sent.current.value === value) return false;
      sent.current = { value };
      return true;
    },
    forget: () => {
      sent.current = null;
    },
  };
}

/** A field's label, with "Saved" after a save. */
function Label({ htmlFor, text, field, saver }: { htmlFor?: string; text: string; field: FieldKey; saver: InfoSaver }) {
  return (
    <div className="ow-typed__label-row">
      {htmlFor === undefined ? (
        <span className="ow-details__label">{text}</span>
      ) : (
        <label className="ow-details__label" htmlFor={htmlFor}>
          {text}
        </label>
      )}
      <span role="status" className="ow-typed__saved">
        {saver.saved === field ? t.saved : ""}
      </span>
    </div>
  );
}

export function FieldError({ id, message }: { id: string; message: string | null }) {
  if (message === null) return null;
  return (
    <p id={id} className="ow-field__error">
      {message}
    </p>
  );
}

/**
 * A text box's draft, kept apart from the saved value. It follows `saved`
 * only while it holds nothing unsaved: once typed in, it stays until a save
 * of what it holds succeeds (`settle`) or it is put back (`reset`).
 */
function useDraft(saved: string) {
  const [s, setS] = useState({ draft: saved, prev: saved, dirty: false });
  let current = s;
  if (saved !== s.prev) {
    current = { draft: s.dirty ? s.draft : saved, prev: saved, dirty: s.dirty };
    setS(current);
  }
  return {
    draft: current.draft,
    setDraft: (draft: string) => setS((x) => ({ ...x, draft, dirty: true })),
    settle: (text: string) => setS((x) => (x.draft === text ? { ...x, dirty: false } : x)),
    reset: (draft: string) => setS((x) => ({ ...x, draft, dirty: false })),
  };
}

/** Notes (a text area); a one-line box when not `multiline`. */
function TextInfo({
  field,
  label,
  value,
  multiline,
  patch,
  maxLength,
  disabledReason,
  saver,
}: {
  field: FieldKey;
  label: string;
  value: string | null;
  multiline: boolean;
  /** The patch that stores `clean`; null clears the field. */
  patch: (clean: string | null) => InfoPatch;
  /** The most characters a one-line box takes. */
  maxLength?: number;
} & Omit<TypedProps, "detail">) {
  const id = useId();
  const { draft, setDraft, settle } = useDraft(value ?? "");
  const sent = useSent<string | null>(value ?? "");

  const commit = (text: string) => {
    const clean = cleanText(text);
    if (clean === value || !sent.once(clean)) return;
    void saver.save(field, patch(clean)).then((ok) => {
      // Saved: the draft is in step again, so it follows the new value.
      if (ok) settle(text);
      else sent.forget();
    });
  };
  useOnLeave(() => {
    if (disabledReason === null) commit(draft);
  });

  const common = {
    id,
    className: multiline ? "ow-input ow-textarea ow-typed__notes" : "ow-input",
    value: draft,
    disabled: disabledReason !== null,
    title: disabledReason ?? undefined,
    onChange: (e: { target: { value: string } }) => setDraft(e.target.value),
    onBlur: () => commit(draft),
  };
  return (
    <div className="ow-details__typed">
      <Label htmlFor={id} text={label} field={field} saver={saver} />
      {multiline ? (
        <textarea {...common} rows={4} />
      ) : (
        <input
          {...common}
          type="text"
          maxLength={maxLength}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
          }}
        />
      )}
    </div>
  );
}

/**
 * The Notes section's body: one box (owner's feedback, issue 208). The typed
 * Description was folded into Notes by the album's migration 2; the
 * model's description in a tagger's section is apart and stays.
 */
export function NotesFields(props: TypedProps & { fields: readonly Field[] }) {
  const shown = fieldsIn(props.fields, "notes");
  if (shown.length === 0) return <p className="ow-details__label">{t.noFields}</p>;
  return (
    <>
      {shown.map((f) => {
        if (f.id === "title") {
          return (
            <TextInfo
              key={f.id}
              {...props}
              field="title"
              label={t.title}
              value={props.detail.title}
              multiline={false}
              maxLength={MAX_SHORT_CHARS}
              patch={(title) => ({ title })}
            />
          );
        }
        if (f.id === "notes") {
          return (
            <TextInfo
              key={f.id}
              {...props}
              field="notes"
              label={t.notes}
              value={props.detail.notes}
              multiline
              patch={(notes) => ({ notes })}
            />
          );
        }
        return <OwnField key={f.id} {...props} field={f} />;
      })}
    </>
  );
}

/** The longest value of a one-line field (Rust checks the same). */
export const MAX_SHORT_CHARS = 200;

/** The owner's own fields of the Place section, under Place name. */
export function PlaceOwnFields(props: TypedProps & { fields: readonly Field[] }) {
  return (
    <>
      {fieldsIn(props.fields, "place")
        .filter((f) => !f.builtin)
        .map((f) => (
          <OwnField key={f.id} {...props} field={f} />
        ))}
    </>
  );
}

/**
 * One field of the owner's own (issue 311): a box for text, a list to pick
 * one from, or a group of check boxes to pick several. A choice the photo
 * has that is no longer in the field's list stays, marked, until changed.
 */
export function OwnField({ detail, disabledReason, saver, field }: TypedProps & { field: Field }) {
  const key: FieldKey = `field:${field.id}`;
  const saved = detail.fields[field.id] ?? [];
  const id = useId();
  // What was picked last, until the photo's details hold it: a second tick
  // made before they are read again builds on the first, not on the old list.
  const [picked, setPicked] = useState<{ values: string[]; over: string } | null>(null);
  const savedKey = JSON.stringify(saved);
  if (picked !== null && (savedKey === JSON.stringify(picked.values) || savedKey !== picked.over)) setPicked(null);
  const held = picked?.values ?? saved;
  const send = (values: string[]) => {
    setPicked({ values, over: savedKey });
    void saver.save(key, { fields: { [field.id]: values } }).then((ok) => {
      if (!ok) setPicked(null);
    });
  };
  if (field.kind === "short" || field.kind === "long") {
    return (
      <TextInfo
        field={key}
        label={field.name}
        value={saved[0] ?? null}
        multiline={field.kind === "long"}
        maxLength={field.kind === "short" ? MAX_SHORT_CHARS : undefined}
        patch={(clean) => ({ fields: { [field.id]: clean === null ? [] : [clean] } })}
        disabledReason={disabledReason}
        saver={saver}
      />
    );
  }
  const gone = held.filter((v) => !field.choices.includes(v));
  const choices = [...field.choices, ...gone];
  const shown = (c: string) => (gone.includes(c) ? t.choiceGone(c) : c);
  if (field.kind === "one") {
    return (
      <div className="ow-details__typed">
        <Label htmlFor={id} text={field.name} field={key} saver={saver} />
        <span className="ow-select">
          <select
            id={id}
            className="ow-input ow-select__control"
            value={held[0] ?? ""}
            disabled={disabledReason !== null}
            title={disabledReason ?? undefined}
            onChange={(e) => send(e.target.value === "" ? [] : [e.target.value])}
          >
            <option value="">{t.noChoice}</option>
            {choices.map((c) => (
              <option key={c} value={c}>
                {shown(c)}
              </option>
            ))}
          </select>
        </span>
      </div>
    );
  }
  return (
    <div className="ow-details__typed" role="group" aria-label={field.name} title={disabledReason ?? undefined}>
      <Label text={field.name} field={key} saver={saver} />
      {choices.map((c) => (
        <Checkbox
          key={c}
          label={shown(c)}
          checked={held.includes(c)}
          disabled={disabledReason !== null}
          onChange={(on) => send(on ? [...held, c] : held.filter((v) => v !== c))}
        />
      ))}
    </div>
  );
}

const sameName = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/**
 * A person on the photo. Pressing the name shows the photos with them, as a
 * keyword's chip does; a second person narrows it to the photos with both
 * (owner's feedback on 0.2.23, issue 356). Only a name that is in the filter
 * has an x, which takes it out of the filter (issue 359).
 */
function PersonChip({ name }: { name: string }) {
  const on = useGridStore((s) => (s.query.filter.people ?? []).some((p) => sameName(p, name)));
  const toggle = () => {
    const grid = useGridStore.getState();
    const { people = [], ...filter } = grid.query.filter;
    const next = on ? people.filter((p) => !sameName(p, name)) : [...people, name];
    grid.setQuery({ ...grid.query, filter: next.length === 0 ? filter : { ...filter, people: next } });
  };
  return (
    <Tooltip text={on ? t.personOff(name) : t.personOn(name)}>
      <Chip label={name} active={on} pressed={on} onClick={toggle} {...(on ? { onRemove: toggle, removeLabel: t.personOff(name) } : {})} />
    </Tooltip>
  );
}

/** The People section's body: chips, and a box with suggestions. */
export function PeopleField({ detail, disabledReason, saver }: TypedProps) {
  const id = useId();
  const listId = `${id}-list`;
  const savedKey = detail.people.join("\n");
  const { draft: namesKey, setDraft: setNamesKey, settle } = useDraft(savedKey);
  const names = namesKey === "" ? [] : namesKey.split("\n");
  const [text, setText] = useState("");
  const [known, setKnown] = useState<PersonCount[]>([]);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const disabled = disabledReason !== null;

  useEffect(() => {
    let live = true;
    api()
      .invoke("album_people")
      .then((people) => {
        if (live) setKnown(people);
      })
      .catch(() => {
        // Suggestions are a help; without them the field still works.
      });
    return () => {
      live = false;
    };
  }, []);

  const send = (next: string[]) => {
    const key = next.join("\n");
    if (key === namesKey) return;
    setNamesKey(key);
    void saver.save("people", { people: next.length === 0 ? null : next }).then((ok) => {
      if (ok) settle(key);
    });
  };
  const add = (typed: string[]) => send(addNames(names, typed, known));

  const suggestions = open && !disabled ? suggestionsFor(known, names, text) : [];
  const choose = (name: string) => {
    setText("");
    setActive(-1);
    add([name]);
  };

  const onChange = (value: string) => {
    if (value.includes(",")) {
      const { names: done, rest } = splitAtCommas(value);
      add(done);
      setText(rest);
    } else {
      setText(value);
    }
    setActive(-1);
    setOpen(true);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" && suggestions.length > 0) {
      e.preventDefault();
      setActive((i) => (i + 1) % suggestions.length);
    } else if (e.key === "ArrowUp" && suggestions.length > 0) {
      e.preventDefault();
      setActive((i) => (i <= 0 ? suggestions.length - 1 : i - 1));
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (active >= 0 && suggestions[active] !== undefined) choose(suggestions[active]);
      else if (text.trim() !== "") {
        add([text]);
        setText("");
      }
    } else if (e.key === "Escape" && suggestions.length > 0) {
      e.preventDefault();
      e.stopPropagation();
      setOpen(false);
    } else if (e.key === "Backspace" && text === "" && names.length > 0) {
      send(names.slice(0, -1));
    }
  };

  const onBlur = () => {
    setOpen(false);
    if (text.trim() !== "") {
      add([text]);
      setText("");
    }
  };

  return (
    <div className="ow-details__typed">
      <Label htmlFor={id} text={t.people} field="people" saver={saver} />
      {names.length > 0 && (
        <div className="ow-details__chips">
          {names.map((name) => (
            <PersonChip key={name} name={name} />
          ))}
          {!disabled && (
            <MenuButton
              icon="minus"
              label={t.takeOff}
              entries={names.map((name) => ({
                id: name,
                label: name,
                icon: "person",
                onSelect: () => send(names.filter((n) => n !== name)),
              }))}
            />
          )}
        </div>
      )}
      <div className="ow-country-search">
        <input
          id={id}
          className="ow-input ow-country-search__input"
          type="text"
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={suggestions.length > 0}
          aria-controls={listId}
          aria-activedescendant={active >= 0 && suggestions.length > 0 ? `${id}-${active}` : undefined}
          placeholder={t.addName}
          maxLength={MAX_NAME_CHARS * 4}
          value={text}
          disabled={disabled}
          title={disabledReason ?? undefined}
          onChange={(e) => onChange(e.target.value)}
          onFocus={() => setOpen(true)}
          onKeyDown={onKeyDown}
          onBlur={onBlur}
        />
        {suggestions.length > 0 && (
          <ul id={listId} role="listbox" aria-label={t.suggestions} className="ow-country-search__list">
            {suggestions.map((name, i) => (
              <li
                key={name}
                id={`${id}-${i}`}
                role="option"
                aria-selected={i === active}
                className="ow-country-search__option"
                onMouseDown={(e) => {
                  e.preventDefault();
                  choose(name);
                }}
              >
                {name}
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

/**
 * The "Use the camera's date" link, shown while a typed date exists; it
 * reads "Clear the date" when the file has no date of its own to go back to.
 */
export function CameraDateLink({
  detail,
  disabledReason,
  onUse,
}: {
  detail: PhotoDetail;
  disabledReason: string | null;
  onUse(): void;
}) {
  if (detail.date.typed === null) return null;
  return (
    <button
      type="button"
      className="ow-typed__link"
      disabled={disabledReason !== null}
      title={disabledReason ?? undefined}
      onClick={onUse}
    >
      <Icon name={detail.date.camera === null ? "x" : "undo"} size="sm" />
      {detail.date.camera === null ? t.clearDate : t.useCameraDate}
    </button>
  );
}

export interface DateEditorProps {
  detail: PhotoDetail;
  saver: InfoSaver;
  /**
   * The editor is done. `refocus` is true when it closed from inside
   * (Enter, Esc or the link), so focus goes back to the pen
   * button; false when focus left it.
   */
  onClose(refocus: boolean): void;
}

/**
 * The Taken row's date and time editor (owner's feedback on 0.2.3, issue
 * 278; it was the Date and time section's box before). A text box that
 * follows the date rules, and beside it the calendar button that opens the
 * browser's date and time picker (issue 208). A picked date is saved at
 * once and the editor stays, so a time can be picked too; Enter or focus
 * leaving the editor saves and closes it. A value that breaks the rules
 * shows its error and keeps it open. Esc puts the value back and closes.
 * Only shown in an album that can be changed.
 */
export function DateEditor({ detail, saver, onClose }: DateEditorProps) {
  const id = useId();
  const errorId = `${id}-error`;
  const { draft, setDraft, settle, reset } = useDraft(shownDate(detail));
  const [error, setError] = useState<string | null>(null);
  const sent = useSent<string | null>(`${detail.date.effective}|${detail.date.typed}`);
  const cancelled = useRef(false);
  const box = useRef<HTMLInputElement>(null);

  useEffect(() => {
    box.current?.focus();
    box.current?.select();
  }, []);

  const send = (value: string | null, text: string) => {
    if (!sent.once(value)) return;
    void saver.save("date", { date_override: value }).then((ok) => {
      if (ok) settle(text);
      else sent.forget();
    });
  };

  /** Applies the date rules to `text`: false when it is not a date, so the editor stays. */
  const commit = (leaving: boolean, text = draft): boolean => {
    const outcome = dateOutcome(text, detail);
    switch (outcome.kind) {
      case "none":
        if (!leaving) setError(null);
        return true;
      case "restore":
        if (!leaving) {
          reset(shownDate(detail));
          setError(null);
        }
        return true;
      case "error":
        if (!leaving) setError(outcome.message);
        return false;
      case "send":
        if (!leaving) setError(null);
        send(outcome.value, text);
        return true;
    }
  };
  const finish = (refocus: boolean, text = draft) => {
    if (commit(false, text)) onClose(refocus);
  };
  // The calendar and clock (owner's feedback, issue 208): a date and time
  // input kept out of sight, opened by the button beside the box.
  const picker = useRef<HTMLInputElement>(null);
  const picked = parseDate(draft) ?? "";
  // Moving to another photo, or the panel closing, saves a valid value.
  useOnLeave(() => {
    if (!cancelled.current) commit(true);
  });

  return (
    <div
      className="ow-typed__date-editor"
      onBlur={(e) => {
        if (e.relatedTarget instanceof Node && e.currentTarget.contains(e.relatedTarget)) return;
        // Focus that went nowhere in the page (another window, the
        // browser's picker popup) is not leaving the editor.
        if (e.relatedTarget === null && !document.hasFocus()) return;
        finish(false);
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.preventDefault();
        e.stopPropagation();
        cancelled.current = true;
        onClose(true);
      }}
    >
      <div className="ow-typed__date">
        <input
          ref={box}
          id={id}
          className="ow-input"
          type="text"
          aria-label={t.dateTaken}
          value={draft}
          placeholder={t.datePlaceholder}
          aria-invalid={error !== null || undefined}
          aria-describedby={error !== null ? errorId : undefined}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key !== "Enter") return;
            e.preventDefault();
            finish(true);
          }}
        />
        <input
          ref={picker}
          className="ow-typed__picker"
          type="datetime-local"
          step={1}
          tabIndex={-1}
          aria-label={t.pickDate}
          value={picked}
          onChange={(e) => {
            const text = e.target.value.replace("T", " ");
            if (text === "") return;
            setDraft(text);
            commit(false, text);
          }}
        />
        <IconButton
          icon="calendar"
          label={t.pickDate}
          onClick={() => {
            const el = picker.current;
            if (el === null) return;
            if (typeof el.showPicker === "function") el.showPicker();
            else el.focus();
          }}
        />
      </div>
      <FieldError id={errorId} message={error} />
      <CameraDateLink
        detail={detail}
        disabledReason={null}
        onUse={() => {
          cancelled.current = true;
          send(null, detail.date.camera?.replace("T", " ") ?? "");
          onClose(true);
        }}
      />
    </div>
  );
}

/**
 * The Place name box, under the Place section's Coordinates and Country
 * labels (owner's feedback, issue 208: the Location search and the
 * Latitude and Longitude boxes were taken out; Pick on map sets the
 * coordinates). A name needs a place: the box is off until the photo has
 * coordinates.
 */
export function LocationField({ detail, disabledReason, saver }: TypedProps) {
  const id = useId();
  const errorId = `${id}-error`;
  const saved = boxesFor(detail);
  const { draft, setDraft, settle, reset } = useDraft(saved.name);
  const [error, setError] = useState<string | null>(null);
  const sent = useSent<string>(`${saved.lat}
${saved.lon}
${saved.name}|${detail.place.typed}`);
  const noPlace = saved.lat === "" || saved.lon === "";
  const off = disabledReason ?? (noPlace ? t.nameNeedsCoordinates : null);

  const commit = (name: string, leaving: boolean) => {
    const outcome = locationOutcome({ ...saved, name }, detail);
    switch (outcome.kind) {
      case "none":
        if (!leaving) setError(null);
        return;
      case "restore":
        if (!leaving) {
          reset(outcome.boxes.name);
          setError(null);
        }
        return;
      case "error":
        if (!leaving) setError(outcome.message);
        return;
      case "send": {
        if (!leaving) setError(null);
        const key = JSON.stringify(outcome.location);
        if (!sent.once(key)) return;
        void saver.save("location", { location: outcome.location }).then((ok) => {
          if (ok) settle(name);
          else sent.forget();
        });
      }
    }
  };
  useOnLeave(() => {
    if (off === null) commit(draft, true);
  });

  return (
    <div className="ow-details__typed">
      <Label htmlFor={id} text={t.placeName} field="location" saver={saver} />
      <input
        id={id}
        className="ow-input"
        type="text"
        value={draft}
        disabled={off !== null}
        title={off ?? undefined}
        aria-invalid={error !== null || undefined}
        aria-describedby={error !== null ? errorId : undefined}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => commit(draft, false)}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit(draft, false);
        }}
      />
      <FieldError id={errorId} message={error} />
    </div>
  );
}
