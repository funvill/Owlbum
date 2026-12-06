import { describe, expect, it } from "vitest";
import type { ScanProgress } from "../../api/bindings/ScanProgress";
import { albumText } from "../../text/album";
import { estimate, readingLabel, stageStart } from "./reading";
import { viewOnlyReason } from "./banners";
import { fakeStatus } from "../../api/fake/album";

const at = (p: Partial<ScanProgress>): ScanProgress => ({
  phase: "reading",
  found: 100,
  done: 0,
  failed: 0,
  step: 0,
  step_total: 0,
  finished: false,
  cancelled: false,
  ...p,
});

describe("reading bar label", () => {
  it("says Rescanning the folder while walking or before anything is found (issue 228)", () => {
    expect(readingLabel(at({ phase: "walking", found: 0 }), null, 0)).toBe("Rescanning the folder…");
    expect(readingLabel(at({ found: 0 }), null, 0)).toBe(albumText.scanRescan);
  });

  it("says Scanning the folder on a new album's first scan (issue 228)", () => {
    expect(readingLabel(at({ phase: "walking", found: 0 }), null, 0, true)).toBe("Scanning the folder…");
    expect(readingLabel(at({ found: 0 }), null, 0, true)).toBe(albumText.scanFirst);
  });

  it("counts the files found while the walk runs (#317)", () => {
    expect(readingLabel(at({ phase: "walking", found: 12400 }), null, 0, true)).toBe(
      "Scanning the folder… 12,400 found",
    );
    expect(readingLabel(at({ phase: "walking", found: 1 }), null, 0)).toBe("Rescanning the folder… 1 found");
  });

  it("names each stage after the walk with its own count (#317)", () => {
    const matching = at({ phase: "matching", found: 295813, step: 40000, step_total: 295813 });
    expect(readingLabel(matching, null, 0)).toBe("Checking for moved photos 40,000 / 295,813");
    const listing = at({ phase: "listing", found: 295813, step: 120000, step_total: 295813 });
    expect(readingLabel(listing, null, 0)).toBe("Reading photo details 120,000 / 295,813");
    expect(readingLabel(at({ found: 295813, done: 5000 }), null, 0)).toBe("Making thumbnails 5,000 / 295,813");
    const readBack = at({ phase: "read_back", found: 295813, done: 295813, step: 10, step_total: 295813 });
    expect(readingLabel(readBack, null, 0)).toBe("Reading info in the files 10 / 295,813");
  });

  it("gives a time left only while making thumbnails", () => {
    const listing = at({ phase: "listing", found: 1000, step: 100, step_total: 1000 });
    const start = { phase: "listing" as const, done: 0, at: 0 };
    expect(readingLabel(listing, start, 10_000)).toBe("Reading photo details 100 / 1,000");
  });

  it("works out each stage's estimate from its own start (#317)", () => {
    // 100 details read in 10 s, 900 left: 90 s, so 2 minutes.
    const listing = at({ phase: "listing", found: 1000, step: 100, step_total: 1000 });
    const start = stageStart(at({ phase: "listing", found: 1000, step: 0, step_total: 1000 }), null, 0);
    expect(estimate(listing, start, 10_000)).toBe(albumText.minutesLeft(2));
    // A start from another stage gives no estimate.
    expect(estimate(listing, { phase: "matching", done: 0, at: 0 }, 10_000)).toBeNull();
    // A new stage starts again: the start carries over only within a stage.
    expect(stageStart(listing, start, 5)).toBe(start);
    expect(stageStart(at({ found: 1000, done: 30 }), start, 7)).toEqual({ phase: "reading", done: 30, at: 7 });
    expect(stageStart(at({ phase: "walking", found: 10 }), start, 7)).toBeNull();
  });

  it("counts done of found, with no estimate before 5 files and 2 seconds of reading", () => {
    const start = { phase: "reading" as const, done: 40, at: 0 };
    expect(readingLabel(at({ done: 44 }), start, 10_000)).toBe(albumText.scanReading(44, 100));
    expect(readingLabel(at({ done: 60 }), start, 1_999)).toBe(albumText.scanReading(60, 100));
  });

  it("does not count files that needed no reading as work done", () => {
    // 40 unchanged files were done at once; 10 read in 10 s leaves 50 at 1 s each.
    expect(estimate(at({ done: 50 }), { phase: "reading" as const, done: 40, at: 0 }, 10_000)).toBe(albumText.lessThanAMinute);
    // 10 read in 100 s, 50 left: 500 s, rounded up to 9 minutes.
    expect(estimate(at({ done: 50 }), { phase: "reading" as const, done: 40, at: 0 }, 100_000)).toBe(albumText.minutesLeft(9));
  });

  it("writes hours from 90 minutes and singular units for 1", () => {
    // 5 read in 300 s, 95 left: 5,700 s = 95 minutes.
    expect(estimate(at({ done: 5 }), { phase: "reading" as const, done: 0, at: 0 }, 300_000)).toBe(albumText.hoursLeft(1, 35));
    expect(albumText.hoursLeft(1, 1)).toBe("about 1 hour 1 minute left");
    expect(albumText.minutesLeft(1)).toBe("about 1 minute left");
    expect(albumText.minutesLeft(2)).toBe("about 2 minutes left");
  });

  it("adds the estimate after the count", () => {
    expect(readingLabel(at({ done: 50 }), { phase: "reading" as const, done: 40, at: 0 }, 10_000)).toBe(
      `${albumText.scanReading(50, 100)} · ${albumText.lessThanAMinute}`,
    );
  });
});

describe("view-only reason", () => {
  it("is the first sentence of the banner in force", () => {
    expect(viewOnlyReason(fakeStatus("D:\\Trip", { view_only: "read_only" }))).toBe(
      "View only: this folder can't be written to.",
    );
    expect(viewOnlyReason(fakeStatus("D:\\Trip"))).toBeNull();
  });
});
