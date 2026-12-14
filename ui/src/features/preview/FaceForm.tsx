// Naming a face on its card (docs/07-tagging.md, "Faces"; issue 338).

import { useEffect, useRef, useState } from "react";
import { api } from "../../api";
import type { PersonCount } from "../../api/bindings/PersonCount";
import { Button, TextField } from "../../controls";
import { previewText as t } from "../../text/preview";
import { suggestionsFor } from "../details/typed/rules";

/** How many of the album's people are offered under the box. */
const OFFERED = 3;

export function FaceForm({ name, focus, busy, onName, onCancel }: {
  /** The name it has, or "". */
  name: string;
  /** Puts the caret in the box as the form opens. */
  focus: boolean;
  busy: boolean;
  onName(name: string): void;
  onCancel(): void;
}) {
  const [text, setText] = useState(name);
  const [known, setKnown] = useState<PersonCount[]>([]);
  const form = useRef<HTMLFormElement>(null);
  useEffect(() => {
    let live = true;
    api()
      .invoke("album_people")
      .then((people) => {
        if (live) setKnown(people);
      })
      .catch(() => {
        // Suggestions are a help; a name can be typed without them.
      });
    return () => {
      live = false;
    };
  }, []);
  useEffect(() => {
    if (focus) form.current?.querySelector("input")?.focus();
  }, [focus]);

  const typed = text.trim();
  const offered = typed === name ? (name === "" ? suggestionsFor(known, [], "") : []) : suggestionsFor(known, [name], typed);
  return (
    <form
      ref={form}
      className="ow-face-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (typed !== "" && !busy) onName(typed);
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        // The viewer closes on Escape; here it only leaves the card.
        event.preventDefault();
        event.stopPropagation();
        onCancel();
      }}
    >
      <TextField label={t.whoIsThis} value={text} maxLength={100} onChange={setText} />
      <div className="ow-face-form__names">
        {offered.slice(0, OFFERED).filter((n) => n !== typed).map((n) => (
          <Button key={n} size="sm" onClick={() => onName(n)}>{n}</Button>
        ))}
        <Button size="sm" type="submit" kind="primary" busy={busy} {...(typed === "" ? { disabledReason: t.faceNameRequired } : {})}>
          {t.saveName}
        </Button>
      </div>
    </form>
  );
}
