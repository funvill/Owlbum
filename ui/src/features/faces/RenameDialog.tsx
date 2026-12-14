import { useEffect, useRef, useState } from "react";
import { api } from "../../api";
import type { PersonCount } from "../../api/bindings/PersonCount";
import { Button, Dialog, TextField } from "../../controls";
import { facesText as t } from "../../text/faces";
import type { NamedPerson } from "./sections";

const key = (name: string) => name.trim().replace(/\s+/g, " ").toLowerCase();

/**
 * Another name for a person, on every photo of the album at once
 * (docs/07-tagging.md, "Changing a person's name"; issue 359).
 */
export function RenameDialog({ person, onClose, onRename }: {
  person: NamedPerson;
  onClose(): void;
  /** Answers what went wrong, or null. */
  onRename(from: string, to: string): Promise<string | null>;
}) {
  const { name } = person;
  const [text, setText] = useState(name);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** Everybody in the album, also those with no face. */
  const [people, setPeople] = useState<PersonCount[]>([]);
  const form = useRef<HTMLFormElement>(null);
  useEffect(() => form.current?.querySelector("input")?.select(), []);
  useEffect(() => {
    let live = true;
    api()
      .invoke("album_people")
      .then((known) => {
        if (live) setPeople(known);
      })
      .catch(() => {
        // Only the line about another person needs it.
      });
    return () => {
      live = false;
    };
  }, []);
  const other = people.find((p) => key(p.name) === key(text) && key(p.name) !== key(name))?.name;
  const photos = people.find((p) => key(p.name) === key(name))?.count ?? person.photos;
  const ready = text.trim() !== "" && text.trim() !== name;
  const run = async () => {
    if (!ready || busy) return;
    setBusy(true);
    const failed = await onRename(name, text);
    if (failed === null) return;
    setError(failed);
    setBusy(false);
  };
  return (
    <Dialog
      open
      dirty={ready}
      title={t.renameTitle(name)}
      onClose={onClose}
      actions={
        <>
          <Button onClick={onClose}>{t.cancel}</Button>
          <Button kind="primary" busy={busy} {...(ready ? {} : { disabledReason: t.renameSame })} onClick={() => void run()}>
            {other === undefined ? t.renameYes : t.renameJoin}
          </Button>
        </>
      }
    >
      <form
        ref={form}
        onSubmit={(event) => {
          event.preventDefault();
          void run();
        }}
      >
        <TextField label={t.renameLabel} value={text} maxLength={100} onChange={setText} />
      </form>
      <p role="status">{other === undefined ? t.renameText(photos) : t.renameJoins(other)}</p>
      {error !== null && <p role="alert">{error}</p>}
    </Dialog>
  );
}
