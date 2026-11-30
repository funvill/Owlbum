import { describe, expect, it } from "vitest";
import type { Filter } from "../../api/bindings/Filter";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import type { PhotoTags } from "../../api/bindings/PhotoTags";
import type { MenuEntry, MenuItem } from "../../controls";
import { fakeDetail } from "../../api/fake/photo";
import { filterEntries } from "./filterMenu";

const rows = (entries: MenuEntry[]) => entries.filter((e): e is MenuItem => e !== "separator");
const byId = (entries: MenuEntry[], id: string) => rows(entries).find((e) => e.id === id)!;

function detail(change: Partial<PhotoDetail> = {}): PhotoDetail {
  return {
    ...fakeDetail(7, { width: 3000, height: 2000 }),
    rel_dir: "Trips/Lake",
    format: "jpeg",
    kind: "image",
    duration_ms: null,
    star: false,
    people: ["Ann", "Bo"],
    date: { effective: "2024-06-14T10:00:00", camera: null, typed: null },
    ...change,
  };
}

/** Runs the row `id` (searching submenus) and answers the filter it applied. */
function captured(entries: MenuEntry[], id: string): Filter | undefined {
  const all = rows(entries).flatMap((e) => [e, ...rows(e.submenu ?? [])]);
  all.find((e) => e.id === id)?.onSelect?.();
  return last;
}

let last: Filter | undefined;
const apply = (f: Filter) => {
  last = f;
};
const label = (id: string) => (id === "jpeg" ? "JPEG" : id);

describe("the Filter submenu's rows", () => {
  it("offers day, month, folder, location, kind, format, shape, star and people", () => {
    const entries = filterEntries(detail(), {}, apply, label);
    expect(rows(entries).map((e) => e.label)).toEqual([
      "Same day: 14 June 2024",
      "Same month: June 2024",
      "Same folder: Trips/Lake",
      "Has a location",
      "Only stills",
      "Only JPEG files",
      "Only landscape",
      "Only not starred",
      "Person",
    ]);
    expect(byId(entries, "filter-people").submenu?.map((e) => (e === "separator" ? e : e.label))).toEqual(["Ann", "Bo"]);
  });

  it("adds to the filter in use and keeps the rest of it", () => {
    const filter: Filter = { star: "no", people: ["Ann"] };
    const entries = filterEntries(detail(), filter, apply, label);
    expect(captured(entries, "filter-day")).toEqual({ star: "no", people: ["Ann"], from: "2024-06-14", to: "2024-06-14" });
    expect(captured(entries, "filter-folder")).toEqual({ ...filter, folder: "Trips/Lake" });
    expect(captured(entries, "filter-person-1")).toEqual({ star: "no", people: ["Ann", "Bo"] });
  });

  it("narrows the month to a date range already set, never widening it", () => {
    const entries = filterEntries(detail(), { from: "2024-06-10", to: "2024-07-20" }, apply, label);
    expect(captured(entries, "filter-month")).toEqual({ from: "2024-06-10", to: "2024-06-30" });
  });

  it("disables a row that would change nothing", () => {
    const entries = filterEntries(detail(), { star: "no", people: ["Ann"] }, apply, label);
    expect(byId(entries, "filter-star").disabledReason).toBe("Already filtered this way");
    expect(rows(byId(entries, "filter-people").submenu!)[0]!.disabledReason).toBe("Already filtered this way");
    expect(byId(entries, "filter-day").disabledReason).toBeUndefined();
  });

  it("leaves out what the photo does not have, and names the top folder", () => {
    const entries = filterEntries(
      detail({
        date: { effective: null, camera: null, typed: null },
        place: { lat: null, lon: null, gps: null, typed: false, name: null, country: null, region: null, city: null },
        people: [],
        width: 100,
        height: 100,
        rel_dir: "",
      }),
      {},
      apply,
      label,
    );
    const ids = rows(entries).map((e) => e.id);
    expect(ids).not.toContain("filter-day");
    expect(ids).not.toContain("filter-shape");
    expect(ids).not.toContain("filter-people");
    expect(ids).not.toContain("filter-located");
    expect(byId(entries, "filter-folder").label).toBe("Same folder: top folder");
  });

  it("names the kind of a video, a RAW file and an animated picture", () => {
    const kind = (d: Partial<PhotoDetail>) => byId(filterEntries(detail(d), {}, apply, label), "filter-kind");
    expect(kind({ kind: "video", duration_ms: 1000 }).label).toBe("Only videos");
    expect(kind({ kind: "raw" }).label).toBe("Only RAW");
    expect(kind({ duration_ms: 500 }).label).toBe("Only animated");
    expect(captured([kind({ kind: "raw" })], "filter-kind")).toEqual({ kinds: ["raw"] });
  });

  it("offers each tagger's labels under its name, matching ignoring case (issue 285)", () => {
    const section = (id: string, name: string, labels: string[], objects: string[]) => ({
      id,
      name,
      state: "done" as const,
      description: null,
      written_by: null,
      labels,
      objects: objects.map((label) => ({ label, count: 1 })),
      error: null,
      can_regenerate: false,
      waiting_for: null,
    });
    const tags: PhotoTags = {
      state: "done",
      colour: null,
      taggers: [section("describe", "Description", [], ["dog"]), section("t-1", "Birds", ["Lake", "boat"], [])],
    };
    const entries = filterEntries(detail({ tags }), { tags: [{ kind: "keyword", value: "lake" }] }, apply, label);
    expect(byId(entries, "filter-tagger-0").label).toBe("Description");
    const birds = byId(entries, "filter-tagger-1");
    expect(birds.label).toBe("Birds");
    const labels = rows(birds.submenu!);
    expect(labels.map((k) => k.label)).toEqual(["Lake", "boat"]);
    expect(labels[0]!.disabledReason).toBe("Already filtered this way");
    expect(captured(entries, "filter-tagger-0-0")).toEqual({
      tags: [
        { kind: "keyword", value: "lake" },
        { kind: "object", value: "dog" },
      ],
    });
    // A <tagger name>:value filter is another filter.
    const scoped = filterEntries(
      detail({ tags }),
      { tags: [{ kind: "keyword", value: "lake", tagger: { id: "t-1", name: "Birds" } }] },
      apply,
      label,
    );
    expect(rows(byId(scoped, "filter-tagger-1").submenu!)[0]!.disabledReason).toBeUndefined();
  });
});
