// How the Faces page sorts the album's faces.

import type { AlbumFace } from "../../api/bindings/AlbumFace";

export interface Person {
  name: string;
  faces: AlbumFace[];
}

export interface Sections {
  /** Faces that look like someone named, the surest first. */
  guessed: Person[];
  /** Unknown faces that look alike. */
  alike: AlbumFace[][];
  /** Every other face with no name, the largest first. */
  others: AlbumFace[];
  named: Person[];
}

const size = (f: AlbumFace) => f.region.w * f.width * f.region.h * f.height;

/** The faces by `name`, the person with most of them first. */
function byName(faces: AlbumFace[], name: (f: AlbumFace) => string): Person[] {
  const people = new Map<string, AlbumFace[]>();
  for (const f of faces) {
    const held = people.get(name(f));
    if (held === undefined) people.set(name(f), [f]);
    else held.push(f);
  }
  return [...people].map(([n, list]) => ({ name: n, faces: list })).sort((a, b) => b.faces.length - a.faces.length);
}

export function sectionsOf(faces: readonly AlbumFace[]): Sections {
  const unnamed = faces.filter((f) => f.region.label === "");
  const sure = (f: AlbumFace) => f.guess?.percent ?? 0;
  const guessed = byName(
    unnamed.filter((f) => f.guess !== null).sort((a, b) => sure(b) - sure(a)),
    (f) => f.guess?.name ?? "",
  );
  const alike = new Map<number, AlbumFace[]>();
  const others: AlbumFace[] = [];
  for (const f of unnamed) {
    if (f.guess !== null) continue;
    if (f.group === null) others.push(f);
    else alike.set(f.group, [...(alike.get(f.group) ?? []), f]);
  }
  return {
    guessed,
    alike: [...alike].sort((a, b) => a[0] - b[0]).map(([, list]) => list),
    others: others.sort((a, b) => size(b) - size(a)),
    named: byName(faces.filter((f) => f.region.label !== ""), (f) => f.region.label),
  };
}
