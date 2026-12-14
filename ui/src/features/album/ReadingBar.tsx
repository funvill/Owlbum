import { useEffect, useState } from "react";
import { ProgressBar } from "../../controls";
import { albumText } from "../../text/album";
import { readingLabel, stageCount } from "./reading";
import { useAlbumStore } from "./session";

/**
 * Shown while a scan runs (docs/04-browsing.md, "Reading bar"): a row of
 * its own, or, `inRow`, at the right end of the filter row. Rescans come and
 * go while files arrive, and a row of its own would move the photos down and
 * up each time (issue 360).
 */
export function ReadingBar({ inRow = false }: { inRow?: boolean }) {
  const p = useAlbumStore((s) => s.reading);
  const start = useAlbumStore((s) => s.readStart);
  const firstScan = useAlbumStore((s) => s.firstScan);
  const [now, setNow] = useState(() => Date.now());
  const shown = p !== null;
  useEffect(() => {
    if (!shown) return;
    // The estimate moves on between events.
    const tick = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(tick);
  }, [shown]);
  if (p === null) return null;
  const count = stageCount(p);
  const label = readingLabel(p, start, now, firstScan);
  return (
    <div
      className={inRow ? "ow-reading ow-reading--in-row" : "ow-reading"}
      role="region"
      aria-label={albumText.readingRegion}
      title={inRow ? label : undefined}
    >
      <ProgressBar
        label={label}
        value={count?.n}
        max={count?.total}
      />
    </div>
  );
}
