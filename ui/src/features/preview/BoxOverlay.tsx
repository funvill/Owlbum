import { useEffect, useRef, useState, type MouseEvent } from "react";
import type { EditPlan } from "../../api/bindings/EditPlan";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import { IconButton } from "../../controls";
import { previewText as t } from "../../text/preview";
import { useAlbumStore, viewOnlyReason } from "../album";
import { busyKey, regenerate, useRegenerateStore } from "../details/regenerate";
import { useShownTags } from "../details/TaggerSection";
import type { ShownBox } from "./BoxCard";
import { BoxCorrections } from "./BoxCorrections";
import { FACES, PERSON, toggleBoxes, useBoxOverlay, type BoxTarget } from "./boxState";
import { regionPolygon } from "./regionGeometry";
import type { Box, View } from "./zoom";
import "./BoxOverlay.css";

/** How long a card stays after the pointer left its box, so it can be reached. */
const LEAVE_MS = 250;

/** A name is being typed: passing over another box must not swap the card. */
const naming = () => document.activeElement?.closest(".ow-person-picker") != null;

/** Whether what the details panel points at means this box. */
const means = (target: BoxTarget, box: ShownBox) =>
  (target.tagger === box.tagger || target.tagger === box.source) &&
  // A Faces tagger's "face" is every face it found, named or not.
  (target.label === box.label || (box.tagger === FACES && target.label === "face" && target.region === undefined)) &&
  (target.region === undefined || target.region === box.id);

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

  // The box under the pointer, kept a moment so that its card can be reached.
  const [over, setOver] = useState<number | null>(null);
  const leaving = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(leaving.current), []);
  const enter = (id: number) => {
    window.clearTimeout(leaving.current);
    setOver(id);
  };
  const leave = () => {
    window.clearTimeout(leaving.current);
    leaving.current = window.setTimeout(() => setOver(null), LEAVE_MS);
  };

  const all: ShownBox[] = [
    ...(tags?.taggers.flatMap((tagger) =>
      (tagger.regions ?? []).map((box) => ({ ...box, tagger: tagger.id }))) ?? []),
    ...(tags?.manual_regions ?? []).map((box) => ({ ...box, tagger: PERSON })),
    ...(tags?.faces ?? []).map((box) => ({ ...box, tagger: FACES })),
  ].sort((a, b) => b.w * b.h - a.w * a.h);
  const pointed = all.filter((box) => highlight !== null && means(highlight, box));
  // The part of the photo Look closer looked at is not a thing it found: it
  // shows only while the details panel points at it (issue 354).
  const boxes = highlight !== null ? pointed : visible ? all.filter((box) => !box.part || box.id === selected?.region) : [];

  const pin = (box: ShownBox) =>
    useBoxOverlay.setState({ selected: { photo: detail.id, tagger: box.tagger, label: box.label, region: box.id } });
  const select = (event: MouseEvent<SVGSVGElement>) => {
    event.stopPropagation();
    const hits = document.elementsFromPoint(event.clientX, event.clientY)
      .filter((el) => svg.current?.contains(el))
      .map((el) => el.getAttribute("data-region"))
      .filter((id): id is string => id !== null);
    if (hits.length === 0) return;
    const previous = hits.indexOf(String(selected?.region));
    const box = all.find((b) => String(b.id) === hits[(previous + 1) % hits.length]);
    if (!box) return;
    enter(box.id);
    pin(box);
  };

  const active = visible ? all.find((box) => box.id === (over ?? selected?.region) && !box.part) : undefined;
  const from = active === undefined ? undefined : tags?.taggers.find((x) => x.id === (active.source ?? active.tagger));
  const looking = useRegenerateStore((s) => from !== undefined && s.busy.includes(busyKey(detail.id, from.id)));
  const toggleLabel = visible ? t.hideBoxes : t.showBoxes;

  return <>
    {boxes.length > 0 && (
      <svg ref={svg} className="ow-box-overlay" viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true"
        style={{ left: view.x, top: view.y, width: fitted.width * view.zoom, height: fitted.height * view.zoom }}
        onClick={select}>
        {boxes.map((box) => {
          const points = regionPolygon(box, plan).map(({ x, y }) => [x, y].join(",")).join(" ");
          if (points === "") return null;
          const line = ["ow-box-overlay__line"];
          if (box.part) line.push("ow-box-overlay__line--part");
          else if (box.checked) line.push("ow-box-overlay__line--checked");
          return <g key={box.id} data-selected={(active?.id ?? selected?.region) === box.id}>
            <polygon points={points} className="ow-box-overlay__outline" vectorEffect="non-scaling-stroke" />
            <polygon points={points} className={line.join(" ")} vectorEffect="non-scaling-stroke" />
            {visible && !box.part && <polygon points={points} data-region={box.id} className="ow-box-overlay__hit"
              onPointerEnter={() => { if (!naming()) enter(box.id); }} onPointerLeave={leave} />}
          </g>;
        })}
      </svg>
    )}
    <BoxCorrections key={detail.id} photo={detail.id} editable={editable} visible={visible} plan={plan} view={view}
      fitted={fitted} active={active} foundBy={from?.name ?? null} looking={looking}
      onRegenerate={from === undefined || !from.can_regenerate ? null
        : () => void regenerate(detail.id, detail.revision, from.id, true)}
      pinned={active !== undefined && selected?.region === active.id} onPin={() => { if (active) pin(active); }}
      onPointerEnter={() => { if (active) enter(active.id); }} onPointerLeave={leave}
      clear={() => { setOver(null); useBoxOverlay.setState({ selected: null }); }}>
      <IconButton icon={visible ? "eye" : "eye-off"} pressed={visible} shortcut="B" onClick={toggleBoxes}
        label={all.some((box) => !box.part) ? toggleLabel : t.withoutBoxes(toggleLabel)} />
    </BoxCorrections>
  </>;
}
