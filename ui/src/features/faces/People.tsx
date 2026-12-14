import { useEffect, useRef, useState } from "react";
import { thumbUrl } from "../../api";
import type { AlbumFace } from "../../api/bindings/AlbumFace";
import type { PersonPhoto } from "../../api/bindings/PersonPhoto";
import { Button, IconButton } from "../../controls";
import { facesText as t } from "../../text/faces";
import { useGridStore } from "../grid";
import { FaceCrop } from "./FaceCrop";
import type { NamedPerson } from "./sections";
import { closeFaces } from "./store";

/** At most this many stacks at first: the suggestions come after them. */
const STACKS = 24;
/** A person's photos are drawn this many at a time. */
const PHOTOS = 120;

/**
 * Everybody named, each as a stack with their best face on top, which opens
 * all the photos of that person (docs/07-tagging.md, "Faces"; issue 358).
 */
export function PeopleStacks({ people, from, onOpen }: {
  people: NamedPerson[];
  /** Whose stack was open last: it gets the focus back. */
  from: string | null;
  onOpen(name: string): void;
}) {
  const at = from === null ? -1 : people.findIndex((p) => p.name === from);
  const [limit, setLimit] = useState(Math.max(STACKS, at + 1));
  const last = useRef<HTMLButtonElement>(null);
  useEffect(() => last.current?.focus(), []);
  return (
    <section className="ow-faces__section" aria-label={t.people}>
      <div className="ow-faces__head">
        <h3>{t.people}</h3>
        <span className="ow-faces__count">{t.peopleCount(people.length)}</span>
      </div>
      <ul className="ow-faces__list">
        {people.slice(0, limit).map((p) => (
          <li key={p.name}>
            <button
              type="button"
              className="ow-stack"
              ref={p.name === from ? last : undefined}
              aria-label={t.openPerson(p.name, p.photos)}
              onClick={() => onOpen(p.name)}
            >
              <span className="ow-stack__pile">
                {p.photos > 1 && (
                  <>
                    <span className="ow-stack__under" />
                    <span className="ow-stack__under" />
                  </>
                )}
                <FaceCrop face={p.cover} />
                <span className="ow-face__sure">{p.photos}</span>
              </span>
              <span className="ow-stack__name">{p.name}</span>
            </button>
          </li>
        ))}
      </ul>
      {people.length > limit && (
        <Button size="sm" onClick={() => setLimit(limit + STACKS)}>
          {t.more(Math.min(STACKS, people.length - limit))}
        </Button>
      )}
    </section>
  );
}

interface PersonProps {
  person: NamedPerson;
  editable: boolean;
  busy: boolean;
  onShow(photo: number): void;
  onRename(face: AlbumFace): void;
  /** Gives the person another name everywhere. */
  onRenamePerson(): void;
  onUnname(face: AlbumFace): void;
}

/** How high a photo is drawn, in CSS pixels. */
const HIGH = 180;

/** A place of the photo's own shape. */
const shape = ({ width, height }: { width: number; height: number }) => ({ width: (HIGH * width) / height, aspectRatio: `${width} / ${height}` });

/** All the photos of one person, with their face outlined. */
export function PersonPhotos({ person, editable, busy, onShow, onRename, onRenamePerson, onUnname }: PersonProps) {
  const [limit, setLimit] = useState(PHOTOS);
  const { name, faces, faceless } = person;
  const rest = Math.max(limit - faces.length, 0);
  const hidden = faces.length + faceless.length - limit;
  const inGrid = () => {
    const grid = useGridStore.getState();
    grid.setQuery({ ...grid.query, filter: { people: [name] }, search: null });
    closeFaces();
  };
  return (
    <section aria-label={name}>
      <div className="ow-faces__head">
        <span className="ow-faces__count">{t.photos(person.photos)}</span>
        <Button size="sm" icon="grid" onClick={inGrid}>
          {t.inGrid}
        </Button>
        {editable && (
          <Button size="sm" icon="pencil" busy={busy} onClick={onRenamePerson}>
            {t.renamePerson}
          </Button>
        )}
      </div>
      <ul className="ow-person__photos">
        {faces.slice(0, limit).map((f) => {
          const { x, y, w, h } = f.region;
          const at = (n: number) => `${100 * n}%`;
          // A face the file names is the file's.
          const ours = editable && f.region.checked === true;
          return (
            <li key={f.region.id}>
              <Photo of={f} onShow={onShow}>
                <span className="ow-person__face" style={{ left: at(x), top: at(y), width: at(w), height: at(h) }} />
              </Photo>
              {ours && (
                <div className="ow-face__actions">
                  <IconButton icon="pencil" label={t.rename} busy={busy} onClick={() => onRename(f)} />
                  <IconButton icon="x" label={t.unname(name)} busy={busy} onClick={() => onUnname(f)} />
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {rest > 0 && faceless.length > 0 && (
        <>
          <p className="ow-faces__note">{t.faceless(faceless.length)}</p>
          <ul className="ow-person__photos">
            {faceless.slice(0, rest).map((p: PersonPhoto) => (
              <li key={p.photo}>
                <Photo of={p} onShow={onShow} />
              </li>
            ))}
          </ul>
        </>
      )}
      {hidden > 0 && (
        <Button size="sm" onClick={() => setLimit(limit + PHOTOS)}>
          {t.more(Math.min(PHOTOS, hidden))}
        </Button>
      )}
    </section>
  );
}

function Photo({ of, onShow, children }: {
  of: AlbumFace | PersonPhoto;
  onShow(photo: number): void;
  children?: React.ReactNode;
}) {
  return (
    <button type="button" className="ow-person__photo" style={shape(of)} aria-label={t.showPhoto} onClick={() => onShow(of.photo)}>
      <img src={thumbUrl(of.thumb_key, "s")} alt="" loading="lazy" decoding="async" draggable={false} />
      {children}
    </button>
  );
}
