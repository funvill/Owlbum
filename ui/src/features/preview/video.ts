// Which video is playing, if any (docs/04-browsing.md, "Video").
//
// At most one player exists: the preview's or the viewer's. Nothing plays
// by itself; moving to another photo, closing the viewer, opening the
// viewer from the preview and closing the album all let the player go.

import { create } from "zustand";

/** Where a player is: the preview pane or the full-screen viewer. */
export type VideoPlace = "preview" | "viewer";

interface VideoState {
  /** `${place}:${photoId}` of the player that is open, or null. */
  playing: string | null;
}

export const useVideoStore = create<VideoState>(() => ({ playing: null }));

/** The open player's element, for the viewer's play-and-pause key. */
let element: HTMLVideoElement | null = null;

export const videoKey = (place: VideoPlace, photoId: number) => `${place}:${photoId}`;

/** Replaces the poster with a player that starts at once. */
export function playVideo(place: VideoPlace, photoId: number): void {
  useVideoStore.setState({ playing: videoKey(place, photoId) });
}

/** Lets the player go, wherever it is. */
export function stopVideo(): void {
  element = null;
  if (useVideoStore.getState().playing !== null) useVideoStore.setState({ playing: null });
}

/** The player's element, as it mounts and unmounts. */
export function setVideoElement(el: HTMLVideoElement | null): void {
  element = el;
}

/** Plays or pauses the video at `place`; opens its player when none is open. */
export function toggleVideo(place: VideoPlace, photoId: number): void {
  if (useVideoStore.getState().playing === videoKey(place, photoId) && element !== null) {
    if (element.paused) void element.play().catch(() => {});
    else element.pause();
    return;
  }
  playVideo(place, photoId);
}

/**
 * True where the webview cannot play a video from the `owlbum://` scheme:
 * WebKitGTK on Linux (Tauri issue 3725; docs/03-media-and-scanning.md,
 * "Video playback"). Read from the user agent, which says "X11; Linux"
 * there and "Windows" in WebView2.
 */
export function playsFromBlob(userAgent: string = globalThis.navigator?.userAgent ?? ""): boolean {
  return /\bLinux\b/.test(userAgent) && !/\bWindows\b/.test(userAgent);
}

/** The largest video the Linux player reads into memory; a larger one is not played. */
export const BLOB_MAX = 256 * 1024 * 1024;

/** One part of the file: what the protocol answers at most. */
const PART = 4 * 1024 * 1024;

/**
 * Reads the video at `url` in parts of 4 MiB with `fetch` and answers a
 * `blob:` URL of the whole file, or null when it cannot be read or is
 * larger than `BLOB_MAX`. The caller revokes the URL.
 */
export async function videoBlobUrl(
  url: string,
  signal?: AbortSignal,
  get: typeof fetch = (input, init) => fetch(input, init),
): Promise<string | null> {
  const parts: ArrayBuffer[] = [];
  let type = "";
  let length = 0;
  let total = Number.POSITIVE_INFINITY;
  while (length < total) {
    const reply = await get(url, { headers: { Range: `bytes=${length}-${length + PART - 1}` }, signal });
    if (reply.status !== 206) return null;
    const range = /\/(\d+)$/.exec(reply.headers.get("content-range") ?? "");
    if (range === null) return null;
    total = Number(range[1]);
    if (total > BLOB_MAX) return null;
    type ||= reply.headers.get("content-type") ?? "";
    const part = await reply.arrayBuffer();
    if (part.byteLength === 0) return null;
    parts.push(part);
    length += part.byteLength;
  }
  return URL.createObjectURL(new Blob(parts, { type }));
}
