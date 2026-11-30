import { describe, expect, it } from "vitest";
import type { SectionId } from "../../text/details";
import { fakeDetail } from "../../api/fake/photo";
import type { TaggerTags } from "../../api/bindings/TaggerTags";
import {
  dropAt,
  dropChangesNothing,
  dropSlot,
  isDefaultOrder,
  moveBy,
  placeBefore,
  SECTION_IDS,
  sectionShown,
  sectionTitle,
  wholeOrder,
  withTaggers,
} from "./sections";

const section = (id: string, name: string): TaggerTags => ({
  id,
  name,
  state: "done",
  description: null,
  written_by: null,
  labels: ["heron"],
  objects: [],
  error: null,
  can_regenerate: false,
  waiting_for: null,
});

describe("section order", () => {
  it("makes a stored order whole as Rust does: unknown ids and repeats out, missing ids after", () => {
    expect(wholeOrder(undefined)).toEqual(SECTION_IDS);
    expect(wholeOrder(["exif", "gone", "exif", "notes"])).toEqual([
      "exif",
      "notes",
      "photo",
      "camera",
      "histogram",
      "place",
      "people",
    ]);
    // A stored order from before the Date and time section went (issue 278).
    expect(wholeOrder(["date", "notes"])).not.toContain("date");
    expect(isDefaultOrder(wholeOrder([]))).toBe(true);
    expect(isDefaultOrder(wholeOrder(["exif"]))).toBe(false);
    // "What's in it" went with issue 285; tagger sections are kept where they are.
    expect(wholeOrder(["whatsinit", "tagger:species", "notes", "tagger:a b"]).slice(0, 2)).toEqual([
      "tagger:species",
      "notes",
    ]);
    expect(isDefaultOrder([...SECTION_IDS, "tagger:species"])).toBe(true);
    expect(isDefaultOrder(["tagger:species", ...SECTION_IDS])).toBe(false);
  });

  it("adds this photo's tagger sections it lacks at the end, in list order, titled with their names", () => {
    const d = fakeDetail(1, {
      tags: { state: "done", colour: null, taggers: [section("describe", "Description"), section("t-1", "Birds")] },
    });
    expect(withTaggers(["tagger:t-1", ...SECTION_IDS], d)).toEqual(["tagger:t-1", ...SECTION_IDS, "tagger:describe"]);
    expect(sectionShown("tagger:t-1", d)).toBe(true);
    expect(sectionShown("tagger:gone", d)).toBe(false);
    expect(sectionTitle("tagger:t-1", d)).toBe("Birds");
    expect(sectionTitle("camera", d)).toBe("Camera");
    expect(sectionShown("tagger:t-1", fakeDetail(1, { tags: null }))).toBe(false);
  });

  it("places a section before another or at the end", () => {
    const order: SectionId[] = ["photo", "camera", "notes"];
    expect(placeBefore(order, "notes", "photo")).toEqual(["notes", "photo", "camera"]);
    expect(placeBefore(order, "photo", null)).toEqual(["camera", "notes", "photo"]);
    expect(placeBefore(order, "camera", "camera")).toEqual(order);
  });

  it("moves one place among the sections shown, or not at all at an end", () => {
    const order: SectionId[] = ["photo", "camera", "histogram", "place"];
    const shown: SectionId[] = ["photo", "camera", "place"];
    expect(moveBy(order, shown, "place", -1)).toEqual(["photo", "place", "camera", "histogram"]);
    expect(moveBy(order, shown, "camera", 1)).toEqual(["photo", "place", "camera", "histogram"]);
    expect(moveBy(order, shown, "photo", -1)).toBeNull();
    expect(moveBy(order, shown, "place", 1)).toBeNull();
  });

  it("finds the drop slot from the sections' middles", () => {
    const mids = [50, 150, 250];
    expect(dropSlot(mids, 10)).toBe(0);
    expect(dropSlot(mids, 120)).toBe(1);
    expect(dropSlot(mids, 400)).toBe(3);
    const shown: SectionId[] = ["photo", "camera", "place"];
    expect(dropAt(shown, shown, "place", 0)).toEqual(["place", "photo", "camera"]);
    expect(dropAt(shown, shown, "photo", 3)).toEqual(["camera", "place", "photo"]);
    expect(dropChangesNothing(shown, "camera", 1)).toBe(true);
    expect(dropChangesNothing(shown, "camera", 2)).toBe(true);
    expect(dropChangesNothing(shown, "camera", 0)).toBe(false);
  });
});
