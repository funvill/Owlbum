// The card beside a box on the photo (docs/07-tagging.md, "Boxes"; issue
// 354): what the box is, and what a person can say about it.

import { useLayoutEffect, useRef, useState } from "react";
import type { ObjectRegion } from "../../api/bindings/ObjectRegion";
import { Checkbox, IconButton } from "../../controls";
import { previewText as t } from "../../text/preview";
import { FACES } from "./boxState";

/** A box with the tagger whose list it is in: a tagger's id, "person" or `FACES`. */
export type ShownBox = ObjectRegion & { tagger: string };

/** A box's edges on the stage, in pixels. */
export interface Edges {
  left: number;
  top: number;
  bottom: number;
}

interface Props {
  box: ShownBox;
  at: Edges;
  editable: boolean;
  busy: boolean;
  /** What its tagger is called, when the photo still has that tagger's result. */
  foundBy: string | null;
  onCheck(checked: boolean): void;
  onWrong(): void;
  onRename(): void;
  onMove(): void;
  /** Runs the tagger again; null when it cannot run. */
  onRegenerate: (() => void) | null;
  onPointerEnter(): void;
  onPointerLeave(): void;
}

/** The room between the card and the edge of the stage. */
const MARGIN = 8;

export function BoxCard({ box, at, editable, busy, foundBy, onCheck, onWrong, onRename, onMove, onRegenerate, ...pointer }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState({ left: at.left, top: at.bottom });
  const { left, top, bottom } = at;
  // Under the box, over it when there is no room, else inside the stage. It
  // touches the box, so the pointer can go from one to the other.
  useLayoutEffect(() => {
    const card = ref.current;
    const stage = card?.offsetParent;
    if (card === null || !stage) return;
    const lowest = stage.clientHeight - card.offsetHeight - MARGIN;
    const under = bottom <= lowest ? bottom : top - card.offsetHeight >= 0 ? top - card.offsetHeight : lowest;
    setPlace({
      left: Math.max(MARGIN, Math.min(left, stage.clientWidth - card.offsetWidth - MARGIN)),
      top: Math.max(MARGIN, under),
    });
  }, [left, top, bottom, box.id, box.label, editable]);

  const face = box.tagger === FACES;
  const drawn = box.checked === true && box.source === undefined;
  const score = box.score === null ? null : Math.round(box.score * 100);
  const from = face ? t.faceFromFile : drawn ? t.drawnBox : foundBy === null ? null : t.foundBy(foundBy, score);
  return (
    <div
      ref={ref}
      className="ow-box-card"
      role="group"
      aria-label={t.boxCard(box.label)}
      style={place}
      onPointerDown={(event) => event.stopPropagation()}
      onClick={(event) => event.stopPropagation()}
      onDoubleClick={(event) => event.stopPropagation()}
      {...pointer}
    >
      <div className="ow-box-card__title">{box.label}</div>
      {from !== null && <div className="ow-box-card__from">{from}</div>}
      {editable && !face && (
        <div className="ow-box-card__actions">
          {!drawn && <Checkbox label={t.correct} checked={box.checked === true} disabled={busy} onChange={onCheck} />}
          <IconButton icon="x" label={drawn ? t.removeBox : t.wrong} busy={busy} onClick={onWrong} />
          <IconButton icon="pencil" label={t.renameBox} busy={busy} onClick={onRename} />
          <IconButton icon="crop" label={t.moveBox} busy={busy} onClick={onMove} />
          {onRegenerate !== null && <IconButton icon="rescan" label={t.lookAgain} busy={busy} onClick={onRegenerate} />}
        </div>
      )}
    </div>
  );
}
