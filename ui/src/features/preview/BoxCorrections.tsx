import { useRef, useState, type PointerEvent, type ReactNode } from "react";
import { api, toAppError } from "../../api";
import type { BoxChange } from "../../api/bindings/BoxChange";
import type { EditPlan } from "../../api/bindings/EditPlan";
import type { ObjectRegion } from "../../api/bindings/ObjectRegion";
import { Button, Dialog, TextField } from "../../controls";
import { previewText as t } from "../../text/preview";
import { regionPolygon, uprightPoint, type RegionRect } from "./regionGeometry";
import type { Box, View } from "./zoom";

interface Props {
  children: ReactNode;
  editable: boolean;
  photo: number;
  selected: ObjectRegion | undefined;
  plan: EditPlan | null;
  view: View;
  fitted: Box;
  clear: () => void;
}

type Point = ReturnType<typeof uprightPoint>;
type Draft = { region: ObjectRegion | null; label: string; rect: RegionRect };

export function BoxCorrections({ children, editable, photo, selected, plan, view, fitted, clear }: Props) {
  const [mode, setMode] = useState<"draw" | "move" | null>(null);
  const [preview, setPreview] = useState<RegionRect | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const drag = useRef<{ start: Point; original: ObjectRegion | undefined } | null>(null);

  const reset = () => {
    drag.current = null;
    setMode(null);
    setPreview(null);
  };
  const submit = async (region: ObjectRegion | null, change: BoxChange) => {
    setBusy(true);
    setError(null);
    try {
      await api().invoke("photo_object_box", { id: photo, region, change });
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

  return <>
    <div className="ow-box-control" onPointerDown={(event) => event.stopPropagation()} onDoubleClick={(event) => event.stopPropagation()}>
      {children}
      {editable && <>
        <Button size="sm" aria-pressed={mode === "draw"} busy={busy}
          onClick={() => mode === "draw" ? reset() : setMode("draw")}>{t.drawBox}</Button>
        {selected && mode === null && <>
          <span>{selected.label}</span>
          <Button size="sm" busy={busy} onClick={() => setMode("move")}>{t.moveBox}</Button>
          <Button size="sm" busy={busy}
            onClick={() => setDraft({ region: selected, label: selected.label, rect: selected })}>{t.renameBox}</Button>
          <Button size="sm" busy={busy}
            onClick={() => void submit(selected, { kind: "remove" })}>{t.removeBox}</Button>
        </>}
        {mode !== null && <>
          <Button size="sm" onClick={reset}>{t.cancelBox}</Button>
          <span role="status">{mode === "draw" ? t.drawBoxHint : t.moveBoxHint}</span>
        </>}
        {error !== null && draft === null && <span role="alert">{error}</span>}
      </>}
    </div>
    {editable && mode !== null && (
      <svg className="ow-box-drawing" onClick={(event) => event.stopPropagation()}
        onDoubleClick={(event) => event.stopPropagation()} viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true"
        style={{ left: view.x, top: view.y, width: fitted.width * view.zoom, height: fitted.height * view.zoom }}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.stopPropagation();
          drag.current = { start: point(event), original: mode === "move" ? selected : undefined };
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
