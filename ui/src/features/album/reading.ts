import type { ScanProgress } from "../../api/bindings/ScanProgress";
import { albumText } from "../../text/album";

/**
 * Where the current stage of this scan started: its count on the stage's
 * first event, and when (ms). Each stage after the walk has its own count
 * (#317): `step` while matching or listing, `done` while making thumbnails.
 */
export interface ReadStart {
  phase: ScanProgress["phase"];
  done: number;
  at: number;
}

/** No estimate until this many files have been read… */
export const ESTIMATE_AFTER_FILES = 5;
/** …and this long has been spent reading. */
export const ESTIMATE_AFTER_MS = 2000;

/** The current stage's count and total, or null while walking or idle. */
export function stageCount(p: ScanProgress): { n: number; total: number } | null {
  switch (p.phase) {
    case "matching":
    case "listing":
    case "read_back":
      return p.step_total > 0 ? { n: p.step, total: p.step_total } : null;
    case "reading":
      return p.found > 0 ? { n: p.done, total: p.found } : null;
    default:
      return null;
  }
}

/** The start of the stage `p` is in, carried over from `start` while the stage lasts. */
export function stageStart(p: ScanProgress, start: ReadStart | null, now: number): ReadStart | null {
  if (start !== null && start.phase === p.phase) return start;
  const c = stageCount(p);
  return c === null ? null : { phase: p.phase, done: c.n, at: now };
}

/**
 * The time left in the current stage, as words, or null when there is none
 * yet (docs/04-browsing.md, "Reading bar", "Estimate"). Unchanged files are
 * counted in `done` at once, so only files read since `start` count as work.
 */
export function estimate(p: ScanProgress, start: ReadStart | null, now: number): string | null {
  const c = stageCount(p);
  if (start === null || c === null || start.phase !== p.phase) return null;
  const read = c.n - start.done;
  const elapsed = now - start.at;
  if (read < ESTIMATE_AFTER_FILES || elapsed < ESTIMATE_AFTER_MS) return null;
  const seconds = ((elapsed / 1000) / read) * Math.max(0, c.total - c.n);
  if (seconds < 60) return albumText.lessThanAMinute;
  const minutes = Math.ceil(seconds / 60);
  if (minutes >= 90) return albumText.hoursLeft(Math.floor(minutes / 60), minutes % 60);
  return albumText.minutesLeft(minutes);
}

/** The words while the walk runs: a new album's first scan, or a rescan, with the files found so far. */
export function walkingLabel(firstScan: boolean, found = 0): string {
  if (found > 0) return albumText.scanWalking(firstScan, found);
  return firstScan ? albumText.scanFirst : albumText.scanRescan;
}

/** The reading bar's label (docs/04-browsing.md, "Reading bar"). */
export function readingLabel(
  p: ScanProgress,
  start: ReadStart | null,
  now: number,
  firstScan = false,
): string {
  const c = stageCount(p);
  if (c === null) return walkingLabel(firstScan, p.found);
  const base =
    p.phase === "matching"
      ? albumText.scanMatching(c.n, c.total)
      : p.phase === "listing"
        ? albumText.scanListing(c.n, c.total)
        : p.phase === "read_back"
          ? albumText.scanReadBack(c.n, c.total)
          : albumText.scanReading(c.n, c.total);
  // Only the thumbnail pass, the long one, gives a time left: an estimate
  // on a short early stage would read as the time left for the whole scan.
  const left = p.phase === "reading" ? estimate(p, start, now) : null;
  return left === null ? base : `${base} · ${left}`;
}
