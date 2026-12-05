// The open album's photo info fields for the details panel
// (docs/02-data.md, "Photo info fields"; issue 311). The list is read again
// whenever the album's revision moves: Settings changes it with
// `album_fields_set`, which raises the revision.

import { useEffect, useState } from "react";
import { api } from "../../api";
import type { Field } from "../../api/bindings/Field";
import { onLeaveAlbum } from "../album/session";

/** The fields while the list is not read yet: Title, Notes and Place name, all on. */
export const BUILT_IN_FIELDS: readonly Field[] = [
  { id: "title", name: "", kind: "short", section: "notes", enabled: true, property: "title", choices: [], builtin: true, used: 0 },
  { id: "notes", name: "", kind: "long", section: "notes", enabled: true, property: "description", choices: [], builtin: true, used: 0 },
  { id: "place_name", name: "", kind: "short", section: "place", enabled: true, property: "location", choices: [], builtin: true, used: 0 },
];

let last: readonly Field[] = BUILT_IN_FIELDS;
/** The read under way, shared by every section that asks at one revision. */
let reading: { revision: number; list: Promise<Field[]> } | null = null;

function read(revision: number): Promise<Field[]> {
  if (reading === null || reading.revision !== revision) {
    const mine = { revision, list: api().invoke("album_fields") };
    reading = mine;
    const done = () => {
      if (reading === mine) reading = null;
    };
    mine.list.then(done, done);
  }
  return reading.list;
}

/** The album's fields as of `revision`; the list read last until the new one arrives. */
export function useAlbumFields(revision: number): readonly Field[] {
  const [fields, setFields] = useState(last);
  useEffect(() => {
    let gone = false;
    read(revision)
      .then((f) => {
        last = f;
        if (!gone) setFields(f);
      })
      .catch(() => {
        // The panel keeps the list it has; a field save reports its own failure.
      });
    return () => {
      gone = true;
    };
  }, [revision]);
  return fields;
}

/** The fields that are on in `section`, in the album's order. */
export function fieldsIn(fields: readonly Field[], section: Field["section"]): Field[] {
  return fields.filter((f) => f.enabled && f.section === section);
}

/** Forgets the list read last (tests, and leaving an album). */
export function resetAlbumFields(): void {
  last = BUILT_IN_FIELDS;
  reading = null;
}

// The next album has its own list; the last one's must not show in it.
onLeaveAlbum(() => {
  resetAlbumFields();
  return Promise.resolve();
});
