// The tone and colour filters of edited photos: one hidden SVG at the page
// root with one filter per distinct edit key in use
// (docs/06-editing-and-file-actions.md, "How the page draws a plan"). Each
// filter is the tone table (`feComponentTransfer`, type `table`) then the
// colour matrix (`feColorMatrix`), either left out when it changes nothing.
// CSS filter functions such as brightness() are never used: their maths
// differs from the model's.

import { useEffect } from "react";
import { create } from "zustand";
import { filterId } from "./drawing";

interface Held {
  /** The `feColorMatrix` values, or null. */
  matrix: string | null;
  /** The tone table's values, or null. */
  tone: string | null;
  users: number;
}

export const useColourFilters = create<{ held: Record<string, Held> }>(() => ({ held: {} }));

/**
 * Holds the filter for `key` until the answered function is called, for
 * pictures drawn outside React (the map's markers). Each hold is released
 * once.
 */
export function holdColourFilter(key: string, matrix: string | null, tone: string | null): () => void {
  useColourFilters.setState(({ held }) => ({
    held: { ...held, [key]: { matrix, tone, users: (held[key]?.users ?? 0) + 1 } },
  }));
  let released = false;
  return () => {
    if (released) return;
    released = true;
    useColourFilters.setState(({ held }) => {
      const h = held[key];
      if (h === undefined) return { held };
      const next = { ...held };
      if (h.users <= 1) delete next[key];
      else next[key] = { ...h, users: h.users - 1 };
      return { held: next };
    });
  };
}

/** Keeps the filter for `key` while the calling component is mounted; nothing when both parts are null. */
export function useColourFilter(key: string | null, matrix: string | null, tone: string | null): void {
  useEffect(() => {
    if (key === null || (matrix === null && tone === null)) return;
    return holdColourFilter(key, matrix, tone);
  }, [key, matrix, tone]);
}

/** The hidden SVG holding every filter in use. Mounted once, in `App`. */
export function ColourFilters() {
  const held = useColourFilters((s) => s.held);
  return (
    <svg width="0" height="0" aria-hidden="true" focusable="false" style={{ position: "absolute" }}>
      {Object.entries(held).map(([key, h]) => (
        <filter key={key} id={filterId(key)} colorInterpolationFilters="sRGB">
          {h.tone !== null && (
            <feComponentTransfer>
              <feFuncR type="table" tableValues={h.tone} />
              <feFuncG type="table" tableValues={h.tone} />
              <feFuncB type="table" tableValues={h.tone} />
            </feComponentTransfer>
          )}
          {h.matrix !== null && <feColorMatrix type="matrix" values={h.matrix} />}
        </filter>
      ))}
    </svg>
  );
}
