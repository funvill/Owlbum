// The details panel's EXIF section (docs/04-browsing.md, "EXIF section"):
// every tag the file carries, in file order, read with `photo_exif` while
// the section is open (a folded section reads nothing).
//
// A value that can be changed (owner's feedback on 0.2.3, issue 280) has a
// pen button beside its copy button, shown with it while the pointer is
// over the row or focus is in it, as on the Taken row. The pen turns the
// value into a box: Enter or focus leaving saves, Esc puts the value back.
// DateTimeOriginal is the date taken, so its pen opens the Taken row's
// date and time editor. The value is kept in the album
// (`photo_set_exif`); the file changes only when the photo is saved. A
// changed row has the "changed" badge and "Use the file's value". A row
// that cannot be changed says why in its name's tooltip. A view-only
// album has no pens.

import { Fragment, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { api, toAppError } from "../../api";
import type { ExifField } from "../../api/bindings/ExifField";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import { IconButton, Pill, Tooltip } from "../../controls";
import { Icon } from "../../icons";
import { detailsText as t } from "../../text/details";
import { Copyable } from "./copy";
import { DateEditor, FieldError } from "./typed";
import type { InfoSaver } from "./typed/save";

export interface ExifFactsProps {
  detail: PhotoDetail;
  /** Set in a view-only album: nothing can be changed. */
  disabledReason: string | null;
  saver: InfoSaver;
}

/** A row's name tooltip: the name and its group, and why it cannot be changed. */
function nameTitle(f: ExifField, writable: boolean): string {
  const name = `${f.name} (${f.group})`;
  return writable && f.lock !== null ? `${name}. ${t.exifLock[f.lock]}` : name;
}

/** The box that changes one text or number value. */
function ExifEditor({
  id,
  field,
  onClose,
  onSaved,
}: {
  id: number;
  field: ExifField;
  /** `refocus`: it closed from inside (Enter or Esc), so focus goes back to the pen. */
  onClose(refocus: boolean): void;
  onSaved(): void;
}) {
  const boxId = useId();
  const errorId = `${boxId}-error`;
  const [draft, setDraft] = useState(field.value);
  const [error, setError] = useState<string | null>(null);
  const busy = useRef(false);
  const cancelled = useRef(false);
  const box = useRef<HTMLInputElement>(null);

  useEffect(() => {
    box.current?.focus();
    box.current?.select();
  }, []);

  const finish = (refocus: boolean) => {
    if (cancelled.current || busy.current) return;
    if (draft.trim() === field.value.trim()) {
      onClose(refocus);
      return;
    }
    busy.current = true;
    api()
      .invoke("photo_set_exif", { id, group: field.group, tag: field.tag, value: draft })
      .then(
        () => {
          busy.current = false;
          onSaved();
          onClose(refocus);
        },
        (e: unknown) => {
          busy.current = false;
          setError(toAppError(e).message);
        },
      );
  };

  return (
    <div className="ow-details__exif-editor">
      <input
        ref={box}
        className="ow-input"
        type="text"
        aria-label={t.exifValue(field.name)}
        value={draft}
        aria-invalid={error !== null || undefined}
        aria-describedby={error !== null ? errorId : undefined}
        onChange={(e) => {
          setDraft(e.target.value);
          setError(null);
        }}
        onBlur={(e) => {
          // Focus that went nowhere in the page (another window) is not leaving.
          if (e.relatedTarget === null && !document.hasFocus()) return;
          finish(false);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            finish(true);
          } else if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            cancelled.current = true;
            onClose(true);
          }
        }}
      />
      <FieldError id={errorId} message={error} />
    </div>
  );
}

/** One EXIF value: as shown, or its editor. */
function ExifValue({
  field,
  detail,
  disabledReason,
  saver,
  onSaved,
}: {
  field: ExifField;
  detail: PhotoDetail;
  disabledReason: string | null;
  saver: InfoSaver;
  onSaved(): void;
}) {
  const [editing, setEditing] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  const refocus = useRef(false);
  useLayoutEffect(() => {
    if (editing || !refocus.current) return;
    refocus.current = false;
    wrap.current?.querySelector<HTMLElement>(".ow-details__edit")?.focus();
  }, [editing]);

  const close = (again: boolean) => {
    refocus.current = again;
    setEditing(false);
  };
  const writable = disabledReason === null;
  const pen =
    writable && field.edit !== null ? (
      <IconButton
        icon="pencil"
        label={t.editExif(field.name)}
        className="ow-details__copy ow-details__edit"
        onClick={() => setEditing(true)}
      />
    ) : null;
  const [failed, setFailed] = useState<string | null>(null);
  const restoreFile = () => {
    void api()
      .invoke("photo_set_exif", { id: detail.id, group: field.group, tag: field.tag, value: null })
      .then(onSaved, (e: unknown) => setFailed(toAppError(e).message));
  };

  if (editing) {
    return (
      <div ref={wrap} className="ow-details__taken">
        {field.edit === "date" ? (
          <DateEditor detail={detail} saver={saver} onClose={close} />
        ) : (
          <ExifEditor id={detail.id} field={field} onClose={close} onSaved={onSaved} />
        )}
      </div>
    );
  }
  return (
    <div ref={wrap} className="ow-details__taken">
      <Copyable label={field.name} text={field.value} actions={pen}>
        {field.value}
        {field.file_value !== null && (
          <>
            {" "}
            <Tooltip text={t.exifChangedTooltip(field.file_value)}>
              <span className="ow-details__badge" tabIndex={0}>
                <Pill tone="accent">{t.changed}</Pill>
              </span>
            </Tooltip>
          </>
        )}
      </Copyable>
      {field.file_value !== null && writable && (
        <button type="button" className="ow-typed__link" onClick={restoreFile}>
          <Icon name="undo" size="sm" />
          {t.useFileValue}
        </button>
      )}
      <FieldError id={`${detail.id}-${field.group}-${field.tag}-error`} message={failed} />
    </div>
  );
}

/** The EXIF section. */
export function ExifFacts({ detail, disabledReason, saver }: ExifFactsProps) {
  const { id, revision } = detail;
  const [state, setState] = useState<{ id: number; fields: ExifField[] | null } | null>(null);
  // Raised after a change here, so the list is read again at once.
  const [reads, setReads] = useState(0);
  useEffect(() => {
    let live = true;
    api()
      .invoke("photo_exif", { id })
      .then((fields) => live && setState({ id, fields }))
      .catch(() => live && setState({ id, fields: null }));
    return () => {
      live = false;
    };
  }, [id, revision, reads]);
  if (state === null || state.id !== id) return null;
  if (state.fields === null) return <p className="ow-details__muted">{t.exifFailed}</p>;
  if (state.fields.length === 0) return <p className="ow-details__muted">{t.noExif}</p>;
  const writable = disabledReason === null;
  return (
    <dl className="ow-details__rows ow-details__exif">
      {state.fields.map((f, i) => (
        <Fragment key={`${i}:${f.group}:${f.name}`}>
          <dt className="ow-details__label" title={nameTitle(f, writable)}>
            {f.name}
          </dt>
          <dd className="ow-details__value ow-selectable">
            <ExifValue
              field={f}
              detail={detail}
              disabledReason={disabledReason}
              saver={saver}
              onSaved={() => setReads((n) => n + 1)}
            />
          </dd>
        </Fragment>
      ))}
    </dl>
  );
}
