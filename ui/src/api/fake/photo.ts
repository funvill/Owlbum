import type { ExifField } from "../bindings/ExifField";
import type { Histogram } from "../bindings/Histogram";
import type { PhotoCommands } from "../bindings/photo";
import type { PhotoDetail } from "../bindings/PhotoDetail";
import type { ScoreBreakdown } from "../bindings/ScoreBreakdown";
import type { AreaHandlers } from "./types";

/** Counts per histogram channel, as in Rust. */
export const HISTOGRAM_BINS = 64;

/**
 * A photo's details for page tests: a 4032 × 3024 JPEG named
 * `IMG_<id>.jpg` in `2024/Trip`, taken 12 Jun 2024 at 14:03 near the Eiffel
 * Tower, with full camera details. `changes` replaces any field.
 */
export function fakeDetail(id: number, changes: Partial<PhotoDetail> = {}): PhotoDetail {
  const fileName = `IMG_${String(id).padStart(4, "0")}.jpg`;
  return {
    id,
    rel_path: `2024/Trip/${fileName}`,
    rel_dir: "2024/Trip",
    file_name: fileName,
    abs_path: `D:\\Photos\\2024\\Trip\\${fileName}`,
    kind: "image",
    format: "jpeg",
    width: 4032,
    height: 3024,
    size: 3_250_585,
    duration_ms: null,
    thumb_key: `tk${id}`,
    date: { effective: "2024-06-12T14:03:00", camera: "2024-06-12T14:03:00", typed: null },
    place: {
      lat: 48.85837,
      lon: 2.29448,
      gps: { lat: 48.85837, lon: 2.29448 },
      typed: false,
      name: null,
      country: "France",
      region: "Île-de-France",
      city: "Paris",
    },
    camera: {
      camera: "Owlbum Fixture One",
      lens: "Fixture 24-70mm F2.8",
      focal_mm: 35,
      focal35_mm: 52,
      aperture: 5.6,
      shutter_s: 0.004,
      iso: 100,
      bias_ev: -0.7,
      flash: false,
    },
    clipping: { shadows: 0.004, highlights: 0.023 },
    star: false,
    hidden: false,
    people: [],
    description: null,
    notes: null,
    title: null,
    fields: {},
    revision: 1,
    edit_plan: null,
    edit: null,
    tags: null,
    ...changes,
  };
}

/** A histogram for page tests: a gentle hill in every channel. */
export function fakeHistogram(): Histogram {
  const hill = Array.from({ length: HISTOGRAM_BINS }, (_, i) => 10 + Math.round(90 * Math.sin((Math.PI * i) / 63)));
  return { l: hill, r: [...hill], g: [...hill], b: [...hill] };
}

/** A score breakdown for page tests: the spec's example card, 133 in all. */
export function fakeScore(changes: Partial<ScoreBreakdown> = {}): ScoreBreakdown {
  return {
    total: 133,
    analysed: true,
    remeasure: false,
    lines: [
      { label: "Focus", why: "the whole frame is sharper than 80 % of this album", points: 16 },
      { label: "Subject focus", why: "its sharpest part is sharper than 90 % of this album", points: 18 },
      { label: "Exposure", why: "well exposed", points: 19 },
      { label: "Contrast", why: "a full range of tones", points: 4 },
      { label: "Noise", why: "a little grain in smooth areas", points: -2 },
      {
        label: "Colour variety",
        why: "some colour across the frame",
        points: 6,
      },
      { label: "Saturation", why: "vivid colours", points: 5 },
      { label: "Size", why: "24 megapixels, large for this album", points: 10 },
      { label: "Burst", why: "the best shot of its burst", points: 5 },
      { label: "Star", why: "starred", points: 50 },
      { label: "Your nudges", why: "Up pressed 2 times more", points: 2 },
    ],
    ...changes,
  };
}

/** The EXIF tags of a fake photo, as `photo_exif` lists them. */
export function fakeExif(): ExifField[] {
  return [
    { group: "Image", name: "Make", tag: 0x010f, value: "Owlbum", edit: "text", lock: null, file_value: null },
    { group: "Image", name: "Model", tag: 0x0110, value: "Fixture One", edit: "text", lock: null, file_value: null },
    { group: "Image", name: "Orientation", tag: 0x0112, value: "1", edit: null, lock: "structure", file_value: null },
    { group: "Exif", name: "ExposureTime", tag: 0x829a, value: "1/250", edit: "number", lock: null, file_value: null },
    { group: "Exif", name: "FNumber", tag: 0x829d, value: "56/10", edit: "number", lock: null, file_value: null },
    { group: "Exif", name: "DateTimeOriginal", tag: 0x9003, value: "2024-06-12 14:03:00", edit: "date", lock: null, file_value: null },
    { group: "GPS", name: "GPSLatitudeRef", tag: 0x0001, value: "N", edit: null, lock: "place", file_value: null },
  ];
}

/** The fake backend's `photo_` commands. */
export const photoHandlers: AreaHandlers<PhotoCommands> = {
  photo_detail: ({ id }) => fakeDetail(id),
  photo_exif: () => fakeExif(),
  // A picture handed over by its path is not in the fake album.
  photo_find: () => null,
  photo_histogram: () => fakeHistogram(),
  photo_object_box: () => 2,
  photo_face: () => 2,
  photo_faces: () => 2,
  photo_face_people: () => [],
  photo_set_exif: ({ id }) => ({ changed: [id], revision: 2 }),
  photo_set_info: ({ ids }) => ({ changed: ids, revision: 2 }),
  photo_nudge: ({ ids }) => ({ changed: ids, total: 55, revision: 2 }),
  photo_score: () => fakeScore(),
};
