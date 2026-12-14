// Whose face it is (docs/07-tagging.md, "Faces"; issues 338 and 356): the
// album's people, the likeliest first, and a box for a new name.

import { useEffect, useRef, useState } from "react";
import { api } from "../../api";
import type { FacePerson } from "../../api/bindings/FacePerson";
import { Button, TextField } from "../../controls";
import { facesText as t } from "../../text/faces";
import { startsAWord } from "../details/typed/rules";
import "./PersonPicker.css";

export function PersonPicker({ photo, region, name = "", focus, busy, onName, onCancel }: {
  photo: number;
  region: number;
  /** The name it has, or "". */
  name?: string;
  /** Puts the caret in the box as the form opens. */
  focus: boolean;
  busy: boolean;
  onName(name: string): void;
  onCancel?(): void;
}) {
  const [text, setText] = useState(name);
  const [known, setKnown] = useState<FacePerson[]>([]);
  const form = useRef<HTMLFormElement>(null);
  useEffect(() => {
    let live = true;
    api()
      .invoke("photo_face_people", { id: photo, region })
      .then((people) => {
        if (live) setKnown(people);
      })
      .catch(() => {
        // The list is a help; a name can be typed without it.
      });
    return () => {
      live = false;
    };
  }, [photo, region]);
  useEffect(() => {
    if (focus) form.current?.querySelector("input")?.focus();
  }, [focus]);

  const typed = text.trim();
  const offered = known.filter((p) => p.name !== name && (typed === name || startsAWord(p.name, typed)));
  return (
    <form
      ref={form}
      className="ow-person-picker"
      onSubmit={(event) => {
        event.preventDefault();
        if (typed !== "" && !busy) onName(typed);
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || onCancel === undefined) return;
        // The viewer closes on Escape; here it only leaves the card.
        event.preventDefault();
        event.stopPropagation();
        onCancel();
      }}
    >
      <div className="ow-person-picker__new">
        <TextField label={t.whoIsThis} value={text} maxLength={100} onChange={setText} />
        <Button type="submit" kind="primary" busy={busy} {...(typed === "" ? { disabledReason: t.nameRequired } : {})}>
          {t.saveName}
        </Button>
      </div>
      {offered.length > 0 && (
        <ul className="ow-person-picker__list" aria-label={t.names}>
          {offered.map((p) => (
            <li key={p.name}>
              <button
                type="button"
                className="ow-person-picker__name"
                aria-label={p.percent === null ? p.name : t.nameSure(p.name, p.percent)}
                onClick={() => {
                  if (!busy) onName(p.name);
                }}
              >
                <span>{p.name}</span>
                {p.percent !== null && <span className="ow-person-picker__sure">{t.sure(p.percent)}</span>}
              </button>
            </li>
          ))}
        </ul>
      )}
    </form>
  );
}
