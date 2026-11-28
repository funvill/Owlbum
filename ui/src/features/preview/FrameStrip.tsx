// The frame strip over a playing video (docs/04-browsing.md, "Video
// frames"; owner's feedback, issue 226): small pictures at even times
// across the video, the one being played marked; a click goes there. Save
// frame writes the frame on screen as a new photo next to the video.

import { useEffect, useState } from "react";
import { api, toAppError } from "../../api";
import { frameUrl } from "../../api/media";
import { IconButton, showToast } from "../../controls";
import { previewText as t, videoTime } from "../../text/preview";

/** How many frames the strip shows. */
export const STRIP_FRAMES = 10;

/** The times of the strip's frames, in ms: the middle of each tenth of the video. */
export function stripTimes(durationMs: number, n = STRIP_FRAMES): number[] {
  if (!(durationMs > 0)) return [];
  return Array.from({ length: n }, (_, i) => Math.round(((i + 0.5) * durationMs) / n));
}

/** Saves the frame on screen at `ms` as a new photo next to the video. */
export async function saveFrame(photoId: number, ms: number): Promise<void> {
  try {
    const saved = await api().invoke("file_save_frame", { photo_id: photoId, at_ms: Math.max(0, Math.round(ms)) });
    showToast({ kind: "success", message: t.frameSaved(saved.name) });
  } catch (e) {
    showToast({ kind: "error", message: toAppError(e).message });
  }
}

export function FrameStrip({ photoId, video }: { photoId: number; video: HTMLVideoElement }) {
  const [duration, setDuration] = useState(() => video.duration * 1000);
  const [at, setAt] = useState(() => video.currentTime * 1000);

  useEffect(() => {
    const read = () => {
      setDuration(video.duration * 1000);
      setAt(video.currentTime * 1000);
    };
    read();
    video.addEventListener("loadedmetadata", read);
    video.addEventListener("durationchange", read);
    video.addEventListener("timeupdate", read);
    video.addEventListener("seeked", read);
    return () => {
      video.removeEventListener("loadedmetadata", read);
      video.removeEventListener("durationchange", read);
      video.removeEventListener("timeupdate", read);
      video.removeEventListener("seeked", read);
    };
  }, [video]);

  const times = stripTimes(duration);
  if (times.length === 0) return null;
  const step = duration / times.length;
  const current = Math.min(times.length - 1, Math.max(0, Math.floor(at / step)));

  return (
    <div className="ow-frames" role="group" aria-label={t.frames} onDoubleClick={(e) => e.stopPropagation()}>
      <div className="ow-frames__strip">
        {times.map((ms, i) => (
          <button
            key={ms}
            type="button"
            className="ow-frames__frame"
            aria-label={t.goTo(videoTime(ms))}
            aria-current={i === current ? "true" : undefined}
            onClick={() => {
              video.currentTime = ms / 1000;
              setAt(ms);
            }}
          >
            <img src={frameUrl(photoId, ms)} alt="" draggable={false} loading="lazy" />
          </button>
        ))}
        <div className="ow-frames__playhead" style={{ left: `${Math.min(100, (at / duration) * 100)}%` }} />
      </div>
      <IconButton
        icon="image"
        label={t.saveFrame}
        className="ow-frames__save"
        onClick={() => void saveFrame(photoId, video.currentTime * 1000)}
      />
    </div>
  );
}
