import { useRef, useState, type PointerEvent } from "react";
import { api, toAppError } from "../../api";
import type { BoxChange } from "../../api/bindings/BoxChange";
import type { FaceChange } from "../../api/bindings/FaceChange";
import type { EditPlan } from "../../api/bindings/EditPlan";
import type { ObjectRegion } from "../../api/bindings/ObjectRegion";
import { Button, Dialog, IconButton, TextField } from "../../controls";
import { previewText as t } from "../../text/preview";
import { BoxCard, type Edges, type ShownBox } from "./BoxCard";
import { regionPolygon, uprightPoint, type RegionRect } from "./regionGeometry";
import type { Box, View } from "./zoom";

interface Props {
  editable: boolean;
  photo: number;
  /** A box was drawn: the drawn ones have to show. */
  onDrawn: () => void;
  /** The box whose card shows: the one pointed at, else the one clicked. */
  active: ShownBox | undefined;
  /** The name of the tagger that found it. */
  foundBy: string | null;
  /** Its tagger is looking at the photo again. */
  looking: boolean;
  onRegenerate: (() => void) | null;
  onPointerEnter: () => void;
  onPointerLeave: () => void;
  pinned: boolean;
  onPin: () => void;
  plan: EditPlan | null;
  view: View;
  fitted: Box;
  clear: () => void;
}

type Point = ReturnType<typeof uprightPoint>;
type Draft = { region: ObjectRegion | null; label: string; rect: RegionRect };

/** The box as Rust gave it, without what the page added. */
const sent = ({ id, label, score, x, y, w, h }: ObjectRegion): ObjectRegion => ({ id, label, score, x, y, w, h });

export function BoxCorrections({
  editable, photo, onDrawn, active, foundBy, looking, onRegenerate, onPointerEnter, onPointerLeave,
  pinned, onPin, plan, view, fitted, clear,
}: Props) {
  const [mode, setMode] = useState<"draw" | "move" | null>(null);
  /** The box being moved: the pointer leaves it on the way. */
  const [moving, setMoving] = useState<ObjectRegion | undefined>(undefined);
  const [preview, setPreview] = useState<RegionRect | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const drag = useRef<{ start: Point; original: ObjectRegion | undefined } | null>(null);

  const reset = () => {
    drag.current = null;
    setMode(null);
    setMoving(undefined);
    setPreview(null);
  };
  const submit = (region: ObjectRegion | null, change: BoxChange) =>
    run(async () => {
      await api().invoke("photo_object_box", { id: photo, region: region === null ? null : sent(region), change });
      if (change.kind === "draw") onDrawn();
    });
  const face = (region: ObjectRegion, change: FaceChange) =>
    void run(() => api().invoke("photo_face", { id: photo, region: sent(region), change }));
  const run = async (call: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await call();
      setDraft(null);
      reset();
      clear();
    } catch (reason) {
      setError(toAppError(reason).message);
    } finally {
      setBusy(false);
    }
  };
  const point = (event: PointerEvent<SVGSVGElement>) => {
    const bounds = event.currentTarget.getBoundingClientRect();
    return { x: (event.clientX - bounds.left) / bounds.width, y: (event.clientY - bounds.top) / bounds.height };
  };
  const unit = (value: number) => Math.max(0, Math.min(1, value));
  const rectAt = (event: PointerEvent<SVGSVGElement>): RegionRect | null => {
    if (drag.current === null) return null;
    const { start, original } = drag.current;
    const end = point(event);
    if (original) {
      const from = uprightPoint(start, plan);
      const to = uprightPoint(end, plan);
      return {
        x: Math.min(1 - original.w, unit(original.x + to.x - from.x)),
        y: Math.min(1 - original.h, unit(original.y + to.y - from.y)),
        w: original.w, h: original.h,
      };
    }
    if (Math.abs(end.x - start.x) * fitted.width * view.zoom < 3
      || Math.abs(end.y - start.y) * fitted.height * view.zoom < 3) return null;
    const corners = [
      start, end, { x: start.x, y: end.y }, { x: end.x, y: start.y },
    ].map((corner) => uprightPoint(corner, plan));
    const x = unit(Math.min(...corners.map((corner) => corner.x)));
    const y = unit(Math.min(...corners.map((corner) => corner.y)));
    const right = unit(Math.max(...corners.map((corner) => corner.x)));
    const bottom = unit(Math.max(...corners.map((corner) => corner.y)));
    return right > x && bottom > y ? { x, y, w: right - x, h: bottom - y } : null;
  };

  // Where the box is on the stage, for its card.
  const corners = active === undefined ? [] : regionPolygon(active, plan);
  const edges: Edges = {
    left: view.x + Math.min(...corners.map((p) => p.x)) * fitted.width * view.zoom,
    top: view.y + Math.min(...corners.map((p) => p.y)) * fitted.height * view.zoom,
    bottom: view.y + Math.max(...corners.map((p) => p.y)) * fitted.height * view.zoom,
  };

  return <>
    {active !== undefined && corners.length > 0 && mode === null && draft === null && (
      <BoxCard key={active.id} photo={photo} box={active} at={edges} editable={editable} busy={busy || looking} foundBy={foundBy}
        onCheck={(checked) => void submit(active, { kind: checked ? "confirm" : "unconfirm" })}
        onWrong={() => void submit(active, { kind: "remove" })}
        onRename={() => setDraft({ region: active, label: active.label, rect: active })}
        onMove={() => { setMoving(active); setMode("move"); }}
        pinned={pinned} onPin={onPin} onClose={clear}
        onName={(name) => face(active, { kind: "name", name })}
        onUnname={() => face(active, { kind: "unname" })}
        onNotAFace={() => face(active, { kind: "not_a_face" })}
        onRegenerate={onRegenerate} onPointerEnter={onPointerEnter} onPointerLeave={onPointerLeave} />
    )}
    {editable && (
      <div className="ow-box-control" onPointerDown={(event) => event.stopPropagation()} onDoubleClick={(event) => event.stopPropagation()}>
        <IconButton icon="plus" label={t.drawBox} pressed={mode === "draw"} busy={busy}
          onClick={() => mode === "draw" ? reset() : setMode("draw")} />
        {mode !== null && <>
          <Button size="sm" onClick={reset}>{t.cancelBox}</Button>
          <span role="status">{mode === "draw" ? t.drawBoxHint : t.moveBoxHint}</span>
        </>}
        {error !== null && draft === null && <span role="alert">{error}</span>}
      </div>
    )}
    {editable && mode !== null && (
      <svg className="ow-box-drawing" onClick={(event) => event.stopPropagation()}
        onDoubleClick={(event) => event.stopPropagation()} viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true"
        style={{ left: view.x, top: view.y, width: fitted.width * view.zoom, height: fitted.height * view.zoom }}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.stopPropagation();
          drag.current = { start: point(event), original: mode === "move" ? moving : undefined };
          event.currentTarget.setPointerCapture?.(event.pointerId);
        }}
        onPointerMove={(event) => setPreview(rectAt(event))}
        onPointerCancel={reset}
        onPointerUp={(event) => {
          const rect = rectAt(event);
          const original = drag.current?.original;
          reset();
          if (rect === null) return;
          if (original && Math.abs(rect.x - original.x) < 0.001 && Math.abs(rect.y - original.y) < 0.001) return;
          if (original) void submit(original, { kind: "update", label: original.label, ...rect });
          else setDraft({ region: null, label: "", rect });
        }}>
        {preview !== null && <polygon className="ow-box-overlay__line" vectorEffect="non-scaling-stroke"
          points={regionPolygon(preview, plan).map(({ x, y }) => [x, y].join(",")).join(" ")} />}
      </svg>
    )}
    <Dialog open={draft !== null} title={draft?.region === null ? t.drawBox : t.renameBox} onClose={() => { if (!busy) setDraft(null); }}
      actions={<Button kind="primary" busy={busy} {...(draft?.label.trim() ? {} : { disabledReason: t.boxNameRequired })}
        onClick={() => {
          if (draft !== null) void submit(draft.region, { kind: draft.region === null ? "draw" : "update", label: draft.label,
            x: draft.rect.x, y: draft.rect.y, w: draft.rect.w, h: draft.rect.h });
        }}>{t.saveBox}</Button>}>
      {draft !== null && <TextField autoFocus label={t.boxName} value={draft.label} maxLength={100}
        onChange={(label) => setDraft({ ...draft, label })} />}
      {error !== null && <p role="alert">{error}</p>}
    </Dialog>
  </>;
}
