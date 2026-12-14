import type { CSSProperties } from "react";
import { thumbUrl } from "../../api";
import type { AlbumFace } from "../../api/bindings/AlbumFace";

/** The small thumbnail's longest side, in pixels. */
const SMALL = 512;
/** A crop with fewer pixels than this is cut from the larger one. */
const ENOUGH = 120;
/** How much of the picture around the box shows, as a share of the face. */
const AROUND = 0.2;

/** The square of the photo around a face: its place in fractions of the photo, its side in pixels. */
function cropOf({ region: r, width, height }: AlbumFace) {
  const side = Math.min(Math.max(r.w * width, r.h * height) * (1 + 2 * AROUND), width, height);
  const [w, h] = [side / width, side / height];
  const inside = (middle: number, size: number) => Math.min(Math.max(middle - size / 2, 0), 1 - size);
  return { x: inside(r.x + r.w / 2, w), y: inside(r.y + r.h / 2, h), w, h, side };
}

/** The part of a photo's thumbnail that holds a face, as a square. */
export function FaceCrop({ face }: { face: AlbumFace }) {
  const crop = cropOf(face);
  const size = (SMALL * crop.side) / Math.max(face.width, face.height) < ENOUGH ? "m" : "s";
  const style: CSSProperties = {
    width: `${100 / crop.w}%`,
    height: `${100 / crop.h}%`,
    left: `${(-100 * crop.x) / crop.w}%`,
    top: `${(-100 * crop.y) / crop.h}%`,
  };
  return (
    <span className="ow-face-crop">
      <img src={thumbUrl(face.thumb_key, size)} alt="" loading="lazy" decoding="async" draggable={false} style={style} />
    </span>
  );
}
