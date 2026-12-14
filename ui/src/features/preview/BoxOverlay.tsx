import { useRef, type MouseEvent } from "react";
import type { EditPlan } from "../../api/bindings/EditPlan";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import { Button } from "../../controls";
import { previewText as t } from "../../text/preview";
import { useAlbumStore, viewOnlyReason } from "../album";
import { BoxCorrections } from "./BoxCorrections";
import { useShownTags } from "../details/TaggerSection";
import { FACES, toggleBoxes, useBoxOverlay } from "./boxState";
import { regionPolygon } from "./regionGeometry";
import type { Box, View } from "./zoom";
import "./BoxOverlay.css";

export function BoxOverlay({ detail, plan, view, fitted }: {
  detail: PhotoDetail;
  plan: EditPlan | null;
  view: View;
  fitted: Box;
}) {
  const editable = useAlbumStore((s) => s.status !== null && viewOnlyReason(s.status) === null);
  const tags = useShownTags(detail);
  const visible = useBoxOverlay((s) => s.visible);
  const hover = useBoxOverlay((s) => s.hover?.photo === detail.id ? s.hover : null);
  const focus = useBoxOverlay((s) => s.focus?.photo === detail.id ? s.focus : null);
  const selected = useBoxOverlay((s) => s.selected?.photo === detail.id ? s.selected : null);
  const highlight = hover ?? focus;
  const svg = useRef<SVGSVGElement>(null);
  const boxes = [
    ...(tags?.taggers.flatMap((tagger) =>
      (tagger.regions ?? []).map((box) => ({ ...box, tagger: tagger.id }))) ?? []),
    ...(tags?.manual_regions ?? []).map((box) => ({ ...box, tagger: "person" })),
    ...(tags?.faces ?? []).map((box) => ({ ...box, tagger: FACES })),
  ].sort((a, b) => b.w * b.h - a.w * a.h);
  const select = (event: MouseEvent<SVGSVGElement>) => {
    event.stopPropagation();
    const hits = document.elementsFromPoint(event.clientX, event.clientY)
      .filter((el) => svg.current?.contains(el))
      .map((el) => el.getAttribute("data-region"))
      .filter((id): id is string => id !== null);
    if (hits.length === 0) return;
    const previous = hits.indexOf(String(selected?.region));
    const box = boxes.find((b) => String(b.id) === hits[(previous + 1) % hits.length]);
    if (box) useBoxOverlay.setState({ selected: { photo: detail.id, tagger: box.tagger, label: box.label, region: box.id } });
  };

  return <>
    {(visible || highlight !== null) && boxes.length > 0 && (
      <svg ref={svg} className="ow-box-overlay" viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true"
        style={{ left: view.x, top: view.y, width: fitted.width * view.zoom, height: fitted.height * view.zoom }}
        onClick={select} onDoubleClick={(event) => event.stopPropagation()}>
        {boxes.map((box) => {
          if (highlight && (highlight.tagger !== box.tagger || highlight.label !== box.label ||
            (highlight.region !== undefined && highlight.region !== box.id))) return null;
          const points = regionPolygon(box, plan).map(({ x, y }) => [x, y].join(",")).join(" ");
          if (points === "") return null;
          return <g key={box.id} data-selected={selected?.region === box.id}>
            <polygon points={points} className="ow-box-overlay__outline" vectorEffect="non-scaling-stroke" />
            <polygon points={points} className={`ow-box-overlay__line${box.part ? " ow-box-overlay__line--part" : ""}`} vectorEffect="non-scaling-stroke" />
            {visible && <polygon points={points} data-region={box.id} className="ow-box-overlay__hit"
              onPointerDown={(event) => { if (view.zoom <= 1 && event.button === 0) event.stopPropagation(); }} />}
          </g>;
        })}
      </svg>
    )}
    <BoxCorrections key={detail.id} photo={detail.id} editable={editable} plan={plan} view={view} fitted={fitted}
      selected={visible ? boxes.find((box) => box.id === selected?.region && !box.part && box.tagger !== FACES) : undefined}
      clear={() => useBoxOverlay.setState({ selected: null, visible: true })}>
      <Button size="sm" aria-pressed={visible} onClick={toggleBoxes}>{t.boxes}</Button>
      {visible && boxes.length === 0 && <span role="status">{t.noBoxes}</span>}
    </BoxCorrections>
  </>;
}
