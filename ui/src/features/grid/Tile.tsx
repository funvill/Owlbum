import { memo, useState, type CSSProperties, type MouseEvent, type PointerEvent } from "react";
import { thumbUrl } from "../../api";
import type { EditTarget } from "../../api/bindings/EditTarget";
import type { PhotoAt } from "../../api/bindings/PhotoAt";
import type { Row } from "../../api/bindings/Row";
import { Tooltip } from "../../controls";
import { Icon } from "../../icons";
import { gridText } from "../../text/grid";
import { EditedImage } from "../edit/EditedImage";

/** What the page does with the pointer on a tile. Selection is #19's; the rest belong to their own parts. */
export interface TileActions {
  /** A click on the photo (not on its star or stack count). */
  onTileClick?: (at: PhotoAt, event: MouseEvent) => void;
  /** A double-click on the photo: open the viewer. */
  onOpen?: (at: PhotoAt) => void;
  /** A right-click: the photo menu. */
  onMenu?: (at: PhotoAt, event: MouseEvent) => void;
  /** A pointer pressed on the photo: may become a drag out (#42). */
  onPress?: (at: PhotoAt, event: PointerEvent) => void;
  /** The star button: star or unstar this photo only. */
  onStar?: (row: Row) => void;
  /** The stack count: open or fold the stack. */
  onStack?: (row: Row) => void;
}

/** Thumbnail addresses that failed to load, so a tile drawn again does not ask again. */
const failed = new Set<string>();
const FAILED_KEPT = 5000;

/** `m:ss` under an hour, `h:mm:ss` from an hour, rounded down to whole seconds. */
export function videoLength(ms: number): string {
  const all = Math.floor(ms / 1000);
  const h = Math.floor(all / 3600);
  const m = Math.floor((all % 3600) / 60);
  const s = String(all % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

interface TileProps {
  index: number;
  /** Undefined until the row arrives: a placeholder. */
  row: Row | undefined;
  x: number;
  /** In the bottom strip: `x` runs down the strip's height. */
  across?: boolean;
  /** The tile's width and height in the layout (issue 319): its photo's shape at the row's height. */
  w: number;
  h: number;
  thumb: "s" | "m";
  selected: boolean;
  current: boolean;
  tabbable: boolean;
  editTarget: EditTarget;
  /** The pill of an animated picture: its format's label from the registry. */
  animatedLabel: string | null;
  actions: TileActions;
}

/** One tile of the grid, the photo drawn whole inside (docs/04-browsing.md, "Tiles"). */
export const Tile = memo(function Tile({
  index,
  row,
  x,
  across = false,
  w,
  h,
  thumb,
  selected,
  current,
  tabbable,
  editTarget,
  animatedLabel,
  actions,
}: TileProps) {
  const [, redraw] = useState(0);
  // Across, the layout's rows run down the strip: its width is the strip's height.
  const [width, height] = across ? [h, w] : [w, h];
  const style: CSSProperties = { width, height, transform: `translate${across ? "Y" : "X"}(${x}px)` };
  const classes = ["ow-tile"];
  if (selected) classes.push("ow-tile--selected");
  if (current) classes.push("ow-tile--current");

  if (row === undefined) {
    return (
      <div
        role="gridcell"
        data-index={index}
        aria-selected={selected}
        aria-label={gridText.loading}
        tabIndex={tabbable ? 0 : -1}
        className={[...classes, "ow-tile--placeholder"].join(" ")}
        style={style}
      />
    );
  }

  const at: PhotoAt = { id: row.id, index };
  const url = thumbUrl(row.thumb_key, thumb);
  const broken = row.thumb_key === "" || failed.has(url);
  const edited = row.edit_plan !== null;
  const face = row.stack !== null && row.stack.face ? row.stack : null;
  if (row.hidden) classes.push("ow-tile--hidden");
  if (row.star) classes.push("ow-tile--starred");
  if (row.stack?.open === true) classes.push("ow-tile--stack-open");
  const name = gridText.tileName({
    fileName: row.file_name,
    star: row.star,
    hidden: row.hidden,
    score: row.score,
    stack: face === null ? null : face.size,
    edited,
    located: row.located,
  });
  const stop = (e: MouseEvent) => e.stopPropagation();
  const onError = () => {
    if (failed.size >= FAILED_KEPT) failed.clear();
    failed.add(url);
    redraw((n) => n + 1);
  };
  const animated = row.kind !== "video" && row.duration_ms !== null;

  return (
    <Tooltip text={row.rel_path}>
      <div
        role="gridcell"
        data-index={index}
        aria-selected={selected}
        aria-label={name}
        tabIndex={tabbable ? 0 : -1}
        className={classes.join(" ")}
        style={style}
        onClick={(e) => actions.onTileClick?.(at, e)}
        onDoubleClick={() => actions.onOpen?.(at)}
        onPointerDown={(e) => actions.onPress?.(at, e)}
        onContextMenu={(e) => {
          if (actions.onMenu === undefined) return;
          e.preventDefault();
          actions.onMenu(at, e);
        }}
      >
        {broken ? (
          <span className={`ow-tile__missing${row.kind === "video" ? " ow-tile__missing--video" : ""}`}>
            <Icon name={row.kind === "video" ? "video" : "warning"} size="lg" />
            <span className="ow-tile__missing-name">{row.file_name}</span>
          </span>
        ) : row.edit_plan !== null ? (
          // The stored edit, drawn over the unedited thumbnail
          // (docs/06-editing-and-file-actions.md, "Where edits are shown").
          <span className="ow-tile__picture ow-tile__picture--edited">
            <EditedImage
              plan={row.edit_plan}
              src={url}
              boxW={width}
              boxH={height}
              fit="contain"
              onError={onError}
            />
          </span>
        ) : (
          <img
            className="ow-tile__picture"
            src={url}
            alt=""
            decoding="async"
            draggable={false}
            onError={onError}
          />
        )}

        <span className="ow-tile__corner ow-tile__corner--top-left">
          {row.hidden && (
            <span className="ow-tile__badge" role="img" aria-label={gridText.hidden}>
              <Icon name="eye-off" size="sm" />
            </span>
          )}
          {edited && (
            <span
              className={`ow-tile__edit ow-tile__edit--${editTarget}`}
              role="img"
              aria-label={editTarget === "file" ? gridText.editedFile : gridText.editedAlbum}
              title={editTarget === "file" ? gridText.editedFile : gridText.editedAlbum}
            />
          )}
          {row.located && (
            <span className="ow-tile__badge ow-tile__place" role="img" aria-label={gridText.located} title={gridText.located}>
              <Icon name="map-pin" size="sm" />
            </span>
          )}
        </span>

        {face !== null && (
          <span className="ow-tile__corner ow-tile__corner--top-right">
            {actions.onStack === undefined ? (
              <span className={`ow-pill ow-pill--${face.open ? "accent" : "badge"} ow-num ow-tile__stack`}>
                ×{face.size}
              </span>
            ) : (
              <button
                type="button"
                className={`ow-pill ow-pill--${face.open ? "accent" : "badge"} ow-num ow-tile__stack`}
                aria-label={face.open ? gridText.stackFold(face.size) : gridText.stackShow(face.size)}
                title={face.open ? gridText.stackFold(face.size) : gridText.stackShow(face.size)}
                tabIndex={-1}
                onClick={(e) => {
                  stop(e);
                  actions.onStack?.(row);
                }}
                onDoubleClick={stop}
              >
                ×{face.size}
              </button>
            )}
          </span>
        )}

        <span className="ow-tile__corner ow-tile__corner--bottom-left">
          {row.kind === "video" && (
            <span className="ow-pill ow-pill--badge ow-num">
              <Icon name="play" size="sm" />
              {row.duration_ms !== null && videoLength(row.duration_ms)}
            </span>
          )}
          {animated && animatedLabel !== null && <span className="ow-pill ow-pill--badge">{animatedLabel}</span>}
        </span>

        <span className="ow-tile__corner ow-tile__corner--bottom-right">
          {/* The star sits left of the score (owner's feedback on 0.2.2, issue 263). */}
          {actions.onStar !== undefined ? (
            <button
              type="button"
              className={`ow-tile__star${row.star ? " ow-tile__star--on" : ""}`}
              aria-label={row.star ? gridText.unstar : gridText.star}
              tabIndex={-1}
              onClick={(e) => {
                stop(e);
                actions.onStar?.(row);
              }}
              onDoubleClick={stop}
            >
              <Icon name={row.star ? "star-filled" : "star"} size="sm" />
            </button>
          ) : (
            row.star && (
              <span className="ow-tile__star ow-tile__star--on" role="img" aria-label={gridText.starred}>
                <Icon name="star-filled" size="sm" />
              </span>
            )
          )}
          <span
            className="ow-pill ow-pill--badge ow-num"
            role="img"
            aria-label={row.score === null ? gridText.noScore : gridText.score(row.score)}
          >
            {row.score === null ? "–" : row.score}
          </span>
        </span>

        <span className="ow-tile__outline" aria-hidden="true" />
      </div>
    </Tooltip>
  );
});
