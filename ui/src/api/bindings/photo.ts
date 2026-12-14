// Generated from the Rust command registry (src-tauri/src/bindings.rs). Do not edit;
// run scripts/bindings.sh after changing a command, an event or a type.

import type { BoxChange } from "./BoxChange";
import type { ExifField } from "./ExifField";
import type { FaceChange } from "./FaceChange";
import type { FaceIn } from "./FaceIn";
import type { FacePerson } from "./FacePerson";
import type { Histogram } from "./Histogram";
import type { InfoChanged } from "./InfoChanged";
import type { InfoPatch } from "./InfoPatch";
import type { Nudged } from "./Nudged";
import type { ObjectRegion } from "./ObjectRegion";
import type { PhotoDetail } from "./PhotoDetail";
import type { ScoreBreakdown } from "./ScoreBreakdown";

export type PhotoCommands = {
  photo_detail: { args: { id: number }; result: PhotoDetail };
  photo_exif: { args: { id: number }; result: Array<ExifField> };
  photo_face: { args: { id: number; region: ObjectRegion; change: FaceChange }; result: number };
  photo_face_people: { args: { id: number; region: number }; result: Array<FacePerson> };
  photo_faces: { args: { faces: Array<FaceIn>; change: FaceChange }; result: number };
  photo_find: { args: { path: string }; result: number | null };
  photo_histogram: { args: { id: number }; result: Histogram };
  photo_nudge: { args: { ids: Array<number>; delta: number }; result: Nudged };
  photo_object_box: { args: { id: number; region: ObjectRegion | null; change: BoxChange }; result: number };
  photo_score: { args: { id: number }; result: ScoreBreakdown };
  photo_set_exif: { args: { id: number; group: string; tag: number; value: string | null }; result: InfoChanged };
  photo_set_info: { args: { ids: Array<number>; patch: InfoPatch }; result: InfoChanged };
};

export type PhotoEvents = {
};
