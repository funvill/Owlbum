import { beforeEach, describe, expect, it } from "vitest";
import { BLOB_MAX, playsFromBlob, videoBlobUrl } from "./video";

const MiB = 1024 * 1024;

// jsdom has no object URLs: the Blob made is kept to look at.
let made: Blob | null = null;
beforeEach(() => {
  made = null;
  URL.createObjectURL = (b: Blob | MediaSource) => {
    made = b as Blob;
    return "blob:video";
  };
});

/** A fake `fetch` over a file of `total` bytes, answering as `owlbum://video` does. */
function fileOf(total: number, type = "video/webm") {
  const asked: string[] = [];
  const get = (async (_url: string, init?: RequestInit) => {
    const range = (init?.headers as Record<string, string>).Range!;
    asked.push(range);
    const [a, b] = /bytes=(\d+)-(\d+)/.exec(range)!.slice(1).map(Number) as [number, number];
    const end = Math.min(b, total - 1, a + 4 * MiB - 1);
    return new Response(new Uint8Array(end - a + 1).fill(7), {
      status: 206,
      headers: { "content-type": type, "content-range": `bytes ${a}-${end}/${total}` },
    });
  }) as typeof fetch;
  return { get, asked };
}

describe("the Linux video player's Blob", () => {
  it("is used in WebKitGTK on Linux only", () => {
    expect(playsFromBlob("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)")).toBe(true);
    expect(playsFromBlob("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/131.0")).toBe(false);
  });

  it("reads the file in parts of 4 MiB and keeps its type", async () => {
    const { get, asked } = fileOf(9 * MiB);
    const url = await videoBlobUrl("owlbum://video/3", undefined, get);
    expect(url).toBe("blob:video");
    expect(asked).toEqual([`bytes=0-${4 * MiB - 1}`, `bytes=${4 * MiB}-${8 * MiB - 1}`, `bytes=${8 * MiB}-${12 * MiB - 1}`]);
    expect(made!.size).toBe(9 * MiB);
    expect(made!.type).toBe("video/webm");
  });

  it("is not made for a file larger than 256 MB, or one that cannot be read", async () => {
    const big = fileOf(BLOB_MAX + 1);
    expect(await videoBlobUrl("owlbum://video/3", undefined, big.get)).toBeNull();
    expect(big.asked).toHaveLength(1);
    const missing = (async () => new Response(null, { status: 404 })) as typeof fetch;
    expect(await videoBlobUrl("owlbum://video/3", undefined, missing)).toBeNull();
  });
});
