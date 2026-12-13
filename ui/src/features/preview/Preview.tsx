// The preview pane (docs/04-browsing.md, "Preview pane"): the current
// photo on a stage that zooms and pans, and its caption.
//
// It reads the page's one current photo from the grid store, like the
// details panel, so the two never disagree. Which picture is shown follows
// "Which picture is shown": the medium picture at once when the image cache
// has it decoded, else this photo's small thumbnail with the medium one
// swapped in when it is decoded. The preview wants the photo and its
// preload window from the cache on every step ("Image cache and
// preloading").

import { useEffect, useImperativeHandle, useRef, type MouseEvent as ReactMouseEvent, type Ref } from "react";
import type { PhotoAt } from "../../api/bindings/PhotoAt";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import { previewText as t } from "../../text/preview";
import { useAlbumStore, viewOnlyReason } from "../album";
import { useSettingsStore } from "../app";
import { EditMode } from "../edit/EditMode";
import { useBeforeStore } from "../edit/before";
import { notEditable, openEdit, useEditStore } from "../edit/mode";
import { beingSaved, useSaveStore } from "../edit/save";
import { takeEscapeFirst, useGridStore } from "../grid";
import { FlagMark, ScoreToast } from "../organise";
import { Caption } from "./Caption";
import { stagePictures } from "./pictures";
import { useCachedReady, usePreload } from "./preload";
import { useShownRow } from "./shownRow";
import { StageFor } from "./VideoStage";
import { ZoomStage, type ZoomHandle, type ZoomStageProps } from "./ZoomStage";
import "./Preview.css";

export interface PreviewProps {
  /** The current photo's details, from the details panel's read; used only when they are this photo's. */
  detail: PhotoDetail | null;
  /** Double-click at fit: open the viewer on the current photo (#22). */
  onOpen?: (at: PhotoAt) => void;
  /** Right-click on the stage: the photo menu (#38). */
  onMenu?: (at: PhotoAt, event: ReactMouseEvent) => void;
  /** A primary-button press at fit: the start of a drag out (#42). */
  onPress?: (at: PhotoAt, event: { button: number; clientX: number; clientY: number }) => void;
  /** The zoom component's handle, for keys. */
  zoom?: Ref<ZoomHandle>;
}

export function Preview({ detail, onOpen, onMenu, onPress, zoom }: PreviewProps) {
  const { current, pending, row } = useShownRow();
  const selected = useGridStore((s) => s.selection.length);
  const editTarget = useSettingsStore((s) => s.settings?.edit_target ?? "album");
  const editing = useEditStore((s) => s.photoId);
  const before = useBeforeStore((s) => s.held);
  const viewOnly = useAlbumStore((s) => (s.status === null ? null : viewOnlyReason(s.status)));
  const editSaving = useSaveStore((s) => (row === undefined ? null : beingSaved(row, s)));
  usePreload(pending?.index ?? current?.index ?? null);
  // Esc on the review screen sends a zoomed preview back to fit before it
  // does anything else (owner's feedback, issue 251), as in the viewer.
  const stage = useRef<ZoomHandle>(null);
  useImperativeHandle(
    zoom,
    () => ({
      zoomBy: (factor: number) => stage.current?.zoomBy(factor),
      fit: () => stage.current?.fit(),
      zoomed: () => stage.current?.zoomed() ?? false,
    }),
    [],
  );
  useEffect(
    () =>
      takeEscapeFirst(() => {
        const handle = stage.current;
        if (handle === null || !handle.zoomed()) return false;
        handle.fit();
        return true;
      }),
    [],
  );

  if (current === null && pending === null) {
    return (
      <section className="ow-preview" aria-label={t.region}>
        <div className="ow-preview__stage">
          <p className="ow-preview__hint">{t.hint}</p>
        </div>
      </section>
    );
  }

  if (current === null || row === undefined) {
    return (
      <section className="ow-preview" aria-label={t.region} aria-busy="true">
        <div className="ow-preview__stage" />
      </section>
    );
  }

  const own = detail !== null && detail.id === row.id ? detail : null;
  const at = current;
  if (editing === row.id) {
    return (
      <section className="ow-preview" aria-label={t.region}>
        <EditMode />
        <Caption row={row} selected={selected} fullPath={own?.abs_path ?? null} editTarget={editTarget} />
      </section>
    );
  }
  const editBlocked = viewOnly ?? notEditable(row) ?? editSaving ?? undefined;
  return (
    <section className="ow-preview" aria-label={t.region}>
      <div className="ow-preview__stage">
        <StageFor kind={row.kind} photoId={row.id} place="preview">
          <CachedZoomStage
            key={`${row.id}:${row.thumb_key}:${row.edit_plan?.key ?? ""}`}
            ready={row.thumb_key !== ""}
            pictures={stagePictures(row)}
            detail={own}
            aspect={row.aspect}
            plan={row.edit_plan}
            showOriginal={before}
            original={own !== null && own.width > 0 && own.height > 0 ? { width: own.width, height: own.height } : null}
            zoomable={row.kind !== "video"}
            onOpenAtFit={onOpen === undefined ? undefined : () => onOpen(at)}
            onMenu={
              onMenu === undefined
                ? undefined
                : (e) => {
                    // Owlbum's menu replaces the webview's own, as on a tile.
                    e.preventDefault();
                    onMenu(at, e);
                  }
            }
            onPressAtFit={onPress === undefined ? undefined : (e) => onPress(at, e)}
            handle={stage}
          />
        </StageFor>
        <FlagMark place="preview" aspect={shownAspect(row)} />
        <ScoreToast place="preview" aspect={shownAspect(row)} />
      </div>
      <Caption
        row={row}
        selected={selected}
        fullPath={own?.abs_path ?? null}
        editTarget={editTarget}
        actions={{ editBlocked, onEdit: () => void openEdit(row.id) }}
      />
    </section>
  );
}

/** The shown photo's width over height: the edited picture's when it has an edit. */
export function shownAspect(row: { aspect: number; edit_plan: { out: { w: number; h: number } } | null }): number {
  return row.edit_plan === null ? row.aspect : row.edit_plan.out.w / row.edit_plan.out.h;
}

/** The zoom component, showing the medium picture at once when the image cache has it decoded. */
export function CachedZoomStage(props: Omit<ZoomStageProps, "mediumCached">) {
  const cached = useCachedReady(props.pictures.medium);
  return <ZoomStage {...props} mediumCached={cached} />;
}
