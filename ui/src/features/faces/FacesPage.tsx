import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, toAppError } from "../../api";
import type { AlbumFace } from "../../api/bindings/AlbumFace";
import type { AlbumFaces } from "../../api/bindings/AlbumFaces";
import type { FaceChange } from "../../api/bindings/FaceChange";
import { Button, Dialog, EmptyState, IconButton, Slider, showToast } from "../../controls";
import { Icon } from "../../icons";
import { matchKey } from "../../keys";
import { facesText as t } from "../../text/faces";
import { useSettingsStore } from "../app/settings";
import { openSettings } from "../app/settingsOpen";
import { showPhoto, useGridStore } from "../grid";
import { undo } from "../organise";
import { FaceCrop } from "./FaceCrop";
import { PeopleStacks, PersonPhotos } from "./People";
import { PersonPicker } from "./PersonPicker";
import { RenameDialog } from "./RenameDialog";
import { sectionsOf } from "./sections";
import { closeFaces } from "./store";
import "./FacesPage.css";

/** How many faces of a section show until more are asked for. */
const SHOWN = 48;
/** While many photos change the list is read again at most this often. */
const READ_EVERY_MS = 1000;

/** At most this many people and look-alikes are drawn at first, and more on request. */
const GROUPS = 30;

/** The "how alike" slider (issue 361): its ends and where it starts, as in Rust's `regions::likeness`. */
export const ALIKE_LEAST = 50;
export const ALIKE_MOST = 99;
export const ALIKE = 80;
/** The faces are sorted again this long after the slider last moved, and the setting saved. */
const ALIKE_WAIT_MS = 300;

interface Actions {
  editable: boolean;
  busy: boolean;
  selected: ReadonlySet<number>;
  toggle(face: AlbumFace): void;
  change(faces: AlbumFace[], change: FaceChange): void;
  /** Asks for a name for these. */
  ask(faces: AlbumFace[]): void;
}

/** Leaves the page for one of its photos. */
async function show(photo: number): Promise<void> {
  if (!(await showPhoto(photo))) {
    // The filters or the search leave it out.
    const grid = useGridStore.getState();
    grid.setQuery({ ...grid.query, filter: {}, search: null });
    await useGridStore.getState().refresh();
    await showPhoto(photo);
  }
  closeFaces();
}

function Face({ face, on }: { face: AlbumFace; on: Actions }) {
  const { label } = face.region;
  const name = face.guess?.name;
  // A face the file names is the file's.
  const ours = on.editable && (label === "" || face.region.checked === true);
  const picked = on.selected.has(face.region.id);
  return (
    <li>
      <button
        type="button"
        className="ow-face__pick"
        aria-pressed={picked}
        aria-label={face.guess === null ? t.face(label) : t.nameSure(face.guess.name, face.guess.percent)}
        disabled={!ours}
        onClick={() => on.toggle(face)}
      >
        <FaceCrop face={face} />
        {/* A tick, so a picked face shows at a glance (issue 361). */}
        {ours && (
          <span className="ow-face__tick" aria-hidden="true">
            {picked && <Icon name="check" size="sm" />}
          </span>
        )}
        {face.guess !== null && <span className="ow-face__sure">{t.sure(face.guess.percent)}</span>}
      </button>
      <div className="ow-face__actions">
        {ours && name !== undefined && (
          <>
            <IconButton icon="check" label={t.yes(name)} busy={on.busy} onClick={() => on.change([face], { kind: "name", name })} />
            <IconButton icon="x" label={t.no(name)} busy={on.busy} onClick={() => on.change([face], { kind: "not_person", name })} />
          </>
        )}
        {ours && name === undefined && (
          <>
            <IconButton icon="pencil" label={t.whoIsThis} busy={on.busy} onClick={() => on.ask([face])} />
            {label === "" ? (
              <IconButton icon="x" label={t.notAFace} busy={on.busy} onClick={() => on.change([face], { kind: "not_a_face" })} />
            ) : (
              <IconButton icon="x" label={t.unname(label)} busy={on.busy} onClick={() => on.change([face], { kind: "unname" })} />
            )}
          </>
        )}
        <IconButton icon="image" label={t.showPhoto} onClick={() => void show(face.photo)} />
      </div>
    </li>
  );
}

function Section({ faces, on, title, children }: {
  faces: AlbumFace[];
  on: Actions;
  title: string;
  /** The section's button, given the faces that show. */
  children?: (shown: AlbumFace[]) => ReactNode;
}) {
  const [limit, setLimit] = useState(SHOWN);
  const shown = faces.slice(0, limit);
  return (
    <section className="ow-faces__section" aria-label={title}>
      <div className="ow-faces__head">
        <h3>{title}</h3>
        <span className="ow-faces__count">{t.count(faces.length)}</span>
        {on.editable && children?.(shown)}
      </div>
      <ul className="ow-faces__list">
        {shown.map((f) => (
          <Face key={f.region.id} face={f} on={on} />
        ))}
      </ul>
      {faces.length > limit && (
        <Button size="sm" onClick={() => setLimit(limit + SHOWN)}>
          {t.more(Math.min(SHOWN, faces.length - limit))}
        </Button>
      )}
    </section>
  );
}

function DeleteDialog({ open, onClose }: { open: boolean; onClose: (deleted: boolean) => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      // Faces goes first, or it would find them all again.
      for (const x of (await api().invoke("tagging_taggers")).taggers) {
        if (x.method === "find_faces") await api().invoke("tagging_tagger_remove", { id: x.id });
      }
      await api().invoke("album_faces_delete");
      showToast({ kind: "success", message: t.deleted });
      onClose(true);
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open={open}
      alert
      title={t.deleteTitle}
      onClose={() => onClose(false)}
      actions={
        <>
          <Button data-autofocus onClick={() => onClose(false)}>
            {t.cancel}
          </Button>
          <Button danger busy={busy} onClick={() => void run()}>
            {t.deleteYes}
          </Button>
        </>
      }
    >
      <p>{t.deleteText}</p>
      <p>{t.deleteBackups}</p>
      {error !== null && <p role="alert">{error}</p>}
    </Dialog>
  );
}

const sameName = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
const isNamed = (data: AlbumFaces, name: string) => data.faces.some((f) => sameName(f.region.label, name));

/**
 * Every face of the album with who it might be, so that people are named
 * without going through the photos (docs/07-tagging.md, "Faces"; issue 356).
 */
export function FacesPage({ editable }: { editable: boolean }) {
  const saved = useSettingsStore((s) => s.settings?.["faces.alike"] ?? ALIKE);
  const [alike, setAlike] = useState(saved);
  const alikeRef = useRef(alike);
  const alikeTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [data, setData] = useState<AlbumFaces | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<ReadonlySet<number>>(new Set());
  const [asking, setAsking] = useState<AlbumFace[] | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [groups, setGroups] = useState(GROUPS);
  /** Whose photos show instead of the sections. */
  const [open, setOpen] = useState<string | null>(null);
  const [from, setFrom] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const query = useGridStore((s) => s.query);
  const opened = useRef(query);
  const reads = useRef(0);
  const bar = useRef<HTMLDivElement>(null);

  const load = useCallback(() => {
    const mine = ++reads.current;
    return api()
      .invoke("album_faces", { alike: alikeRef.current })
      .then(
        (next) => {
          if (mine !== reads.current) return;
          setData(next);
          // Somebody with no face left has no stack: a later face of theirs does not open it.
          setOpen((name) => (name !== null && isNamed(next, name) ? name : null));
          setError(null);
        },
        (e: unknown) => {
          if (mine === reads.current) setError(toAppError(e).message);
        },
      );
  }, []);
  useEffect(() => {
    void load();
    bar.current?.querySelector("button")?.focus();
    return () => {
      // An answer that comes after the page has closed is not shown.
      reads.current = -1;
      if (alikeTimer.current !== null) clearTimeout(alikeTimer.current);
    };
  }, [load]);
  /** The slider moved: the faces are sorted again, and the place kept as a preference, once it rests. */
  const moveAlike = (value: number) => {
    setAlike(value);
    alikeRef.current = value;
    if (alikeTimer.current !== null) clearTimeout(alikeTimer.current);
    alikeTimer.current = setTimeout(() => {
      alikeTimer.current = null;
      void load();
      void useSettingsStore.getState().update({ "faces.alike": value });
    }, ALIKE_WAIT_MS);
  };
  // Tagging, or a change made elsewhere: the list follows.
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | null = null;
    let stop: (() => void) | null = null;
    let live = true;
    void api()
      .listen("album_changed", () => {
        timer ??= setTimeout(() => {
          timer = null;
          void load();
        }, READ_EVERY_MS);
      })
      .then((off) => {
        if (live) stop = off;
        else off();
      });
    return () => {
      live = false;
      if (timer !== null) clearTimeout(timer);
      stop?.();
    };
  }, [load]);
  // A new search or filter asks for photos.
  useEffect(() => {
    if (query !== opened.current) closeFaces();
  }, [query]);
  const sections = useMemo(() => sectionsOf(data?.faces ?? [], data?.faceless ?? []), [data]);
  const person = sections.named.find((p) => open !== null && sameName(p.name, open));
  // A person opened: the way back gets the focus.
  useEffect(() => {
    if (open !== null) bar.current?.querySelector("button")?.focus();
  }, [open]);
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented || document.querySelector('[aria-modal="true"]') !== null) return;
      if (e.key === "Escape") {
        e.preventDefault();
        if (person === undefined) closeFaces();
        else setOpen(null);
      } else if (editable && matchKey(e, { place: "browse" })?.id === "browse.undo") {
        e.preventDefault();
        void undo().then(load);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [editable, load, person]);

  // A face that is gone is not selected any more.
  const chosen = useMemo(() => (data?.faces ?? []).filter((f) => picked.has(f.region.id)), [data, picked]);

  const change = async (faces: AlbumFace[], what: FaceChange) => {
    if (busy || faces.length === 0) return;
    setBusy(true);
    try {
      await api().invoke("photo_faces", { faces: faces.map(({ photo, region }) => ({ photo, region })), change: what });
      setPicked(new Set());
      setAsking(null);
      if (what.kind === "name") {
        showToast({
          kind: "success",
          message: t.done(faces.length, what.name.trim()),
          action: { label: t.undo, onAction: () => void undo().then(load) },
        });
      }
    } catch (e) {
      showToast({ kind: "error", message: toAppError(e).message });
    }
    await load();
    setBusy(false);
  };
  /** The filter follows the person, without being a new search that closes the page. Answers the way back. */
  const followName = (from: string, to: string) => {
    const grid = useGridStore.getState();
    const people = grid.query.filter.people ?? [];
    if (!people.some((p) => sameName(p, from))) return () => undefined;
    const next = [...people.filter((p) => !sameName(p, from) && !sameName(p, to)), to];
    const before = grid.query;
    const changed = { ...before, filter: { ...before.filter, people: next } };
    const put = (was: typeof before, now: typeof before) => {
      if (useGridStore.getState().query !== was) return;
      if (opened.current === was) opened.current = now;
      grid.setQuery(now);
    };
    put(before, changed);
    return () => put(changed, before);
  };
  /** Answers what went wrong, or null. */
  const rename = async (from: string, to: string): Promise<string | null> => {
    try {
      const { name } = await api().invoke("album_person_rename", { from, to });
      setRenaming(false);
      if (name !== from) {
        const back = followName(from, name);
        const onAction = () => void undo().then(back).then(load);
        showToast({ kind: "success", message: t.renamed(from, name), action: { label: t.undo, onAction } });
      }
      // The person stays open under the new name, also until the list is read.
      setData((was) => was === null ? null : {
        ...was,
        faces: was.faces.map((f) => (sameName(f.region.label, from) ? { ...f, region: { ...f.region, label: name } } : f)),
        faceless: was.faceless.map((p) => (sameName(p.name, from) ? { ...p, name } : p)),
      });
      setOpen(name);
      setFrom(name);
      await load();
      return null;
    } catch (e) {
      return toAppError(e).message;
    }
  };
  const on: Actions = {
    editable,
    busy,
    selected: picked,
    toggle: (f) => {
      const next = new Set(picked);
      if (!next.delete(f.region.id)) next.add(f.region.id);
      setPicked(next);
    },
    change: (faces, what) => void change(faces, what),
    ask: setAsking,
  };
  const first = asking?.[0];
  const hidden = sections.guessed.length + sections.alike.length - groups;

  return (
    <div className="ow-faces" role="region" aria-label={t.title} data-region="faces">
      <div className="ow-faces__bar" ref={bar}>
        <Button icon="chevron-left" onClick={person === undefined ? closeFaces : () => setOpen(null)}>
          {person === undefined ? t.back : t.backToFaces}
        </Button>
        <h2>{person?.name ?? t.title}</h2>
        {chosen.length > 0 && (
          <div className="ow-faces__selection" role="group" aria-label={t.selected(chosen.length)}>
            <span role="status">{t.selected(chosen.length)}</span>
            <Button kind="primary" busy={busy} onClick={() => setAsking(chosen)}>
              {t.nameSelected}
            </Button>
            <Button busy={busy} onClick={() => on.change(chosen, { kind: "not_a_face" })}>
              {t.notFaces}
            </Button>
            <Button onClick={() => setPicked(new Set())}>{t.clear}</Button>
          </div>
        )}
        {chosen.length === 0 && person === undefined && editable && data !== null && data.faces.length > 0 && (
          <div className="ow-faces__selection">
            <Button onClick={() => setDeleting(true)}>{t.deleteData}</Button>
          </div>
        )}
      </div>
      {person !== undefined ? (
        <div className="ow-faces__body" key={person.name}>
          <PersonPhotos
            person={person}
            editable={editable}
            busy={busy}
            onShow={(photo) => void show(photo)}
            onRename={(f) => setAsking([f])}
            onRenamePerson={() => setRenaming(true)}
            onUnname={(f) => on.change([f], { kind: "unname" })}
          />
        </div>
      ) : (
        <div className="ow-faces__body">
          {error !== null && <p role="alert">{error}</p>}
          {data === null && error === null && <p role="status">{t.loading}</p>}
          {data !== null && data.faces.length === 0 && (
            <EmptyState heading={t.none} action={<Button onClick={() => openSettings("tagging")}>{t.settings}</Button>}>
              {t.noneText}
            </EmptyState>
          )}
          {sections.named.length > 0 && (
            <PeopleStacks
              people={sections.named}
              from={from}
              onOpen={(name) => {
                setPicked(new Set());
                setFrom(name);
                setOpen(name);
              }}
            />
          )}
          {data !== null && data.waiting > 0 && <p className="ow-faces__note">{t.waiting(data.waiting)}</p>}
          {sections.guessed.length > 0 && <p className="ow-faces__note">{t.about}</p>}
          {sections.guessed.slice(0, groups).map((p) => (
            <Section key={`guess-${p.name}`} faces={p.faces} on={on} title={t.isThis(p.name)}>
              {(shown) => (
                // Yes is said only to the faces that can be seen.
                <Button size="sm" kind="primary" busy={busy} onClick={() => on.change(shown, { kind: "name", name: p.name })}>
                  {shown.length === 1 ? t.yesOne(p.name) : t.yesAll(shown.length, p.name)}
                </Button>
              )}
            </Section>
          ))}
          {(sections.alike.length > 0 || sections.others.length > 0) && (
            <div className="ow-faces__alike">
              <Slider
                label={t.alikeLabel}
                value={alike}
                min={ALIKE_LEAST}
                max={ALIKE_MOST}
                onChange={moveAlike}
                format={t.alikeValue}
              />
              <span className="ow-faces__count" role="status">
                {t.groups(sections.alike.length)}
              </span>
            </div>
          )}
          {editable && sections.alike.length > 0 && <p className="ow-faces__note">{t.pickHint}</p>}
          {sections.alike.slice(0, Math.max(groups - sections.guessed.length, 0)).map((faces) => (
            <Section key={`alike-${faces.map((f) => f.region.id).join("-")}`} faces={faces} on={on} title={t.alike}>
              {(shown) => (
                <Button size="sm" busy={busy} onClick={() => on.ask(shown)}>
                  {t.nameThese}
                </Button>
              )}
            </Section>
          ))}
          {hidden > 0 && (
            <Button onClick={() => setGroups(groups + GROUPS)}>{t.moreGroups(Math.min(GROUPS, hidden))}</Button>
          )}
          {sections.others.length > 0 && <Section faces={sections.others} on={on} title={t.others} />}
        </div>
      )}
      <Dialog open={first !== undefined} title={t.whoIsThis} onClose={() => setAsking(null)}>
        {asking !== null && first !== undefined && (
          <>
            <ul className="ow-faces__list ow-faces__list--small">
              {asking.slice(0, 8).map((f) => (
                <li key={f.region.id}>
                  <FaceCrop face={f} />
                </li>
              ))}
            </ul>
            <PersonPicker
              photo={first.photo}
              region={first.region.id}
              name={asking.length === 1 ? first.region.label : ""}
              focus
              busy={busy}
              onName={(name) => on.change(asking, { kind: "name", name })}
            />
          </>
        )}
      </Dialog>
      {renaming && person !== undefined && (
        <RenameDialog
          person={person}
          onClose={() => setRenaming(false)}
          onRename={rename}
        />
      )}
      <DeleteDialog
        open={deleting}
        onClose={(deleted) => {
          setDeleting(false);
          if (deleted) void load();
        }}
      />
    </div>
  );
}
