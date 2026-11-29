// A video on the preview's or the viewer's stage (docs/04-browsing.md,
// "Video"): the poster frame with a round play button; a click replaces it
// with the system's player, which starts with sound, and the frame strip
// over it ("Video frames"). If the player cannot play the file, the poster
// comes back with a sentence and Show in folder. On Linux the player
// plays the file read into a Blob, as WebKitGTK cannot play it from the
// owlbum: scheme (issue 156).

import { type ReactNode, useCallback, useEffect, useState } from "react";
import { videoUrl } from "../../api/media";
import { Icon } from "../../icons/Icon";
import { previewText as t } from "../../text/preview";
import { revealPhoto } from "../files/actions";
import { FrameStrip } from "./FrameStrip";
import {
  playsFromBlob,
  setVideoElement,
  stopVideo,
  useVideoStore,
  type VideoPlace,
  playVideo,
  videoBlobUrl,
  videoKey,
} from "./video";
import "./VideoStage.css";

export interface VideoStageProps {
  photoId: number;
  place: VideoPlace;
  /** The poster: the stage that shows the video's thumbnail. */
  children: ReactNode;
}

export function VideoStage({ photoId, place, children }: VideoStageProps) {
  const key = videoKey(place, photoId);
  const playing = useVideoStore((s) => s.playing === key);
  const [failed, setFailed] = useState(false);
  const [element, setElement] = useState<HTMLVideoElement | null>(null);
  // The player's element: for the viewer's play key, and for the frame strip.
  const keep = useCallback((el: HTMLVideoElement | null) => {
    setVideoElement(el);
    setElement(el);
  }, []);

  // Where the webview cannot play from the scheme, the file is read into a
  // Blob first; one that cannot be read, or is too large, cannot be played.
  const [blob, setBlob] = useState<string | null>(null);
  useEffect(() => {
    if (!playing || failed || !playsFromBlob()) return;
    const stop = new AbortController();
    let url: string | null = null;
    const cannot = () => {
      if (stop.signal.aborted) return;
      setFailed(true);
      stopVideo();
    };
    videoBlobUrl(videoUrl(photoId), stop.signal).then((u) => {
      if (u === null) return cannot();
      if (stop.signal.aborted) return URL.revokeObjectURL(u);
      url = u;
      setBlob(u);
    }, cannot);
    return () => {
      stop.abort();
      if (url !== null) URL.revokeObjectURL(url);
      setBlob(null);
    };
  }, [playing, failed, photoId]);

  // Moving to another photo or leaving the page lets the player go.
  useEffect(
    () => () => {
      if (useVideoStore.getState().playing === key) stopVideo();
    },
    [key],
  );

  if (playing && !failed) {
    return (
      <div className="ow-video">
        <video
          ref={keep}
          className="ow-video__player"
          src={playsFromBlob() ? (blob ?? undefined) : videoUrl(photoId)}
          controls
          autoPlay
          onError={() => {
            setFailed(true);
            stopVideo();
          }}
        />
        {element !== null && <FrameStrip photoId={photoId} video={element} />}
      </div>
    );
  }

  return (
    <div className="ow-video">
      {children}
      {failed ? (
        <div className="ow-video__failed" role="status">
          <p>{t.cannotPlay}</p>
          <button type="button" className="ow-video__reveal" onClick={() => void revealPhoto(photoId)}>
            {t.showInFolder}
          </button>
        </div>
      ) : (
        <button
          type="button"
          className="ow-video__play"
          aria-label={t.play}
          onClick={() => playVideo(place, photoId)}
          onDoubleClick={(e) => e.stopPropagation()}
        >
          <Icon name="play" size="lg" />
        </button>
      )}
    </div>
  );
}

/** A video's stage has a play button over its poster; a photo's is the zoom stage alone. */
export function StageFor({
  kind,
  photoId,
  place,
  children,
}: {
  kind: string;
  photoId: number;
  place: VideoPlace;
  children: ReactNode;
}) {
  if (kind !== "video") return children;
  return (
    <VideoStage key={photoId} photoId={photoId} place={place}>
      {children}
    </VideoStage>
  );
}
