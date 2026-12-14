// The details panel (docs/04-browsing.md, "The details panel"): the
// current photo's facts, camera, histogram and place, in foldable
// sections, with the typed-info parts (#24) slotted into their sections,
// and the file's EXIF tags. Each value carries a small copy button (owner's
// feedback on 0.2.2, issue 263, which also took out the panel-wide Copy);
// the file name heading and the Close details button were taken out on the
// owner's feedback (issue 167). The owner puts the sections in their own
// order by dragging a header, or with its menu or Alt+Up and Alt+Down
// (issue 266). Taken is changed in place with the pen button on its row;
// the Date and time section that held the box was taken out (owner's
// feedback on 0.2.3, issue 278). EXIF values change in place the same way
// (issue 280, ExifFacts.tsx). Each tagger with something to show has a
// section of its own, titled with its name (issue 285, TaggerSection.tsx).
//
// The panel holds no current photo of its own. The page's one current
// photo (the grid's, settled by every `query_run`) is passed in, so the
// preview and the details never disagree.

import {
  Fragment,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import type { Field } from "../../api/bindings/Field";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import { Button, IconButton, Menu, Pill, Tooltip, type MenuEntry } from "../../controls";
import { Icon } from "../../icons";
import { detailsText as t, taggerSectionText, type SectionId } from "../../text/details";
import { useAlbumStore, viewOnlyReason } from "../album";
import { copyPaths } from "../files/actions";
import { showOnMap } from "../map/focus";
import { PickPlaceButton } from "../map/PlacePicker";
import { ScoreCard } from "../organise/ScoreCard";
import { Copyable } from "./copy";
import { ExifFacts } from "./ExifFacts";
import { cameraRows, factRows, formatCoordinates, locationText, type FactRow } from "./facts";
import { HistogramSection } from "./HistogramChart";
import {
  dropAt,
  dropChangesNothing,
  dropSlot,
  isDefaultOrder,
  moveBy,
  SECTION_IDS,
  sectionShown,
  sectionTagger,
  sectionTitle,
  useSections,
  withTaggers,
  type Sections,
} from "./sections";
import { fieldsIn, useAlbumFields } from "./albumFields";
import { CameraDateLink, DateEditor, LocationField, NotesFields, PeopleField, PlaceOwnFields, useInfoSaver } from "./typed";
import type { InfoSaver } from "./typed/save";
import { useDetail, type DetailState } from "./useDetail";
import { FaceList, ManualBoxList, TagChip, TaggerSection, usePeopleHeader, useShownTags, useTaggerHeader } from "./TaggerSection";
import "./DetailsPanel.css";

/** The current photo, as the panel is given it. */
export interface CurrentPhoto {
  id: number;
}

export interface DetailsPanelProps {
  /** The page's current photo, or null when nothing is selected. */
  current: CurrentPhoto | null;
  /** `photo_detail` answered `photo_not_found`: re-run the query, which settles the current photo again. */
  onNotFound(): void;
  /**
   * The current photo's details when the page reads them once for both
   * the panel and the preview (`useDetail`); without it the panel reads
   * them itself.
   */
  shared?: DetailState;
}

/** Whether a row's value is worth copying: not a stand-in such as "None" or "Unknown". */
function copyable(row: FactRow): boolean {
  return row.label !== t.path && ![t.unknown, t.noPlace, t.countryLooking].includes(row.value);
}

/**
 * Label and value rows. A row with a real value gets a copy button after
 * it (owner's feedback on 0.2.2, issue 263). `children` may draw a row's
 * whole value instead (Path, with its own button, and Taken).
 */
function Rows({ rows, children }: { rows: FactRow[]; children?: (row: FactRow) => ReactNode }) {
  return (
    <dl className="ow-details__rows">
      {rows.map((row) => (
        <Fragment key={row.label}>
          <dt className="ow-details__label">{row.label}</dt>
          <dd className="ow-details__value">
            {children?.(row) ?? (copyable(row) ? <Copyable label={row.label} text={row.value} /> : row.value)}
          </dd>
        </Fragment>
      ))}
    </dl>
  );
}

/** How a header is moved, as the list of sections hands it down. */
interface SectionMoves {
  /** Moves the section one place up (-1) or down (+1) among those shown; false at that end. */
  move(step: -1 | 1): boolean;
  canMove(step: -1 | 1): boolean;
  /** Puts the default order back. */
  reset(): void;
  isDefault: boolean;
  /** Pointer handlers that drag the section by its header. */
  drag: {
    handlers: {
      onPointerDown(e: PointerEvent<HTMLButtonElement>): void;
      onPointerMove(e: PointerEvent<HTMLButtonElement>): void;
      onPointerUp(e: PointerEvent<HTMLButtonElement>): void;
      onPointerCancel(): void;
    };
    /** Escape while dragging: true when it ended a drag. */
    cancel(): boolean;
    /** The click that ends a drag is not a fold. */
    swallowClick(): boolean;
  };
  /** Where a drop would land, drawn as a line above or below this section. */
  dropLine: "before" | "after" | null;
  dragging: boolean;
}

function Section({
  id,
  title,
  header = null,
  open,
  onToggle,
  moves,
  children,
}: {
  id: SectionId;
  title: string;
  /** Hover text for the title, and a small buttons beside it (a tagger's section). */
  header?: { hint: string | null; action: ReactNode } | null;
  open: boolean;
  onToggle(): void;
  moves: SectionMoves;
  children: ReactNode;
}) {
  const bodyId = useId();
  const [menu, setMenu] = useState<{ at: { x: number; y: number }; header: HTMLButtonElement } | null>(null);

  const onContextMenu = (e: MouseEvent<HTMLButtonElement>) => {
    e.preventDefault();
    // Opened from the keyboard (Shift+F10, the menu key): under the header.
    const box = e.currentTarget.getBoundingClientRect();
    const at = e.clientX === 0 && e.clientY === 0 ? { x: box.left, y: box.bottom } : { x: e.clientX, y: e.clientY };
    setMenu({ at, header: e.currentTarget });
  };
  const onKeyDown = (e: KeyboardEvent<HTMLButtonElement>) => {
    if (e.key === "Escape" && moves.drag.cancel()) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    if (!e.altKey || e.ctrlKey || e.shiftKey || e.metaKey) return;
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    e.stopPropagation();
    moves.move(e.key === "ArrowUp" ? -1 : 1);
  };
  const entries: MenuEntry[] = [
    {
      id: "move_up",
      label: t.moveUp,
      icon: "arrow-up",
      shortcut: t.moveUpKeys,
      ...(moves.canMove(-1) ? {} : { disabledReason: t.atTop }),
      onSelect: () => moves.move(-1),
    },
    {
      id: "move_down",
      label: t.moveDown,
      icon: "arrow-down",
      shortcut: t.moveDownKeys,
      ...(moves.canMove(1) ? {} : { disabledReason: t.atBottom }),
      onSelect: () => moves.move(1),
    },
    "separator",
    {
      id: "reset_order",
      label: t.resetOrder,
      ...(moves.isDefault ? { disabledReason: t.inDefaultOrder } : {}),
      onSelect: moves.reset,
    },
  ];

  const classes = ["ow-details__section"];
  if (moves.dropLine !== null) classes.push(`ow-details__section--drop-${moves.dropLine}`);
  if (moves.dragging) classes.push("ow-details__section--dragging");
  const toggle = (
    <button
      type="button"
      className="ow-details__toggle"
      aria-expanded={open}
      aria-controls={open ? bodyId : undefined}
      onClick={() => {
        if (!moves.drag.swallowClick()) onToggle();
      }}
      onContextMenu={onContextMenu}
      onKeyDown={onKeyDown}
      {...moves.drag.handlers}
    >
      <Icon name={open ? "chevron-down" : "chevron-right"} size="sm" />
      {title}
    </button>
  );
  return (
    <section className={classes.join(" ")} data-section={id}>
      <div className="ow-details__header">
        <h3 className="ow-details__heading">{header === null || header.hint === null ? toggle : <Tooltip text={header.hint}>{toggle}</Tooltip>}</h3>
        {header?.action}
      </div>
      {open && (
        <div id={bodyId} className="ow-details__section-body">
          {children}
        </div>
      )}
      {menu !== null && (
        <Menu
          label={t.sectionMenu(title)}
          at={menu.at}
          entries={entries}
          onClose={() => setMenu(null)}
          returnFocus={menu.header}
        />
      )}
    </section>
  );
}

/** A tagger's section, whose header says which model made it and can ask for it again (issue 354). */
function TaggerHeaderSection({
  detail,
  disabledReason,
  ...section
}: Parameters<typeof Section>[0] & { detail: PhotoDetail; disabledReason: string | null }) {
  const header = useTaggerHeader(detail, sectionTagger(section.id), disabledReason);
  return <Section {...section} header={header} />;
}

/** The People section, whose header has the eye of the faces' boxes (issue 359). */
function PeopleHeaderSection({ detail, ...section }: Parameters<typeof Section>[0] & { detail: PhotoDetail }) {
  return <Section {...section} header={usePeopleHeader(detail)} />;
}

/**
 * The Taken row's value (owner's feedback on 0.2.3, issue 278): the date
 * with its "changed" badge, and while the pointer is over the row or focus
 * is in it, a pen button beside the copy button that turns the value into
 * the date and time editor. A view-only album has no pen. "Use the
 * camera's date" stays under it while a typed date exists.
 */
function TakenValue({
  row,
  detail,
  disabledReason,
  saver,
}: {
  row: FactRow;
  detail: PhotoDetail;
  disabledReason: string | null;
  saver: InfoSaver;
}) {
  const [editing, setEditing] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  const refocus = useRef(false);
  useLayoutEffect(() => {
    if (editing || !refocus.current) return;
    refocus.current = false;
    wrap.current?.querySelector<HTMLElement>(".ow-details__edit")?.focus();
  }, [editing]);

  const pen =
    disabledReason === null ? (
      <IconButton
        icon="pencil"
        label={t.editTaken}
        className="ow-details__copy ow-details__edit"
        onClick={() => setEditing(true)}
      />
    ) : null;
  return (
    <div ref={wrap} className="ow-details__taken">
      {editing ? (
        <DateEditor
          detail={detail}
          saver={saver}
          onClose={(again) => {
            refocus.current = again;
            setEditing(false);
          }}
        />
      ) : (
        <>
          <Copyable label={row.label} text={copyable(row) ? row.value : null} actions={pen}>
            {row.value}
            {detail.date.typed !== null && (
              <>
                {" "}
                <Tooltip text={t.changedTooltip}>
                  <span className="ow-details__badge" tabIndex={0}>
                    <Pill tone="accent">{t.changed}</Pill>
                  </span>
                </Tooltip>
              </>
            )}
          </Copyable>
          <CameraDateLink
            detail={detail}
            disabledReason={disabledReason}
            onUse={() => void saver.save("date", { date_override: null })}
          />
        </>
      )}
      <span role="status" className="ow-typed__saved">
        {saver.saved === "date" ? t.saved : ""}
      </span>
    </div>
  );
}

/**
 * The Photo section: the fact rows, with Taken changed in place, and the
 * Path row (the file's absolute path with a button that copies it).
 */
function PhotoFacts({
  detail,
  disabledReason,
  saver,
}: {
  detail: PhotoDetail;
  disabledReason: string | null;
  saver: InfoSaver;
}) {
  // The colour keyword comes from the scan, not a tagger, so it is shown
  // here, with tagging off too (owner's feedback on 0.2.0, issue 236), as
  // a chip that filters.
  const colour = useShownTags(detail)?.colour ?? null;
  const rows: FactRow[] = [...factRows(detail), { label: t.path, value: detail.abs_path }];
  if (colour !== null) rows.push({ label: taggerSectionText.colour, value: colour });
  return (
    <Rows rows={rows}>
      {(row) =>
        row.label === t.taken ? (
          <TakenValue row={row} detail={detail} disabledReason={disabledReason} saver={saver} />
        ) : row.label === taggerSectionText.colour ? (
          <TagChip kind="keyword" label={row.value} text={row.value} />
        ) : row.label === t.path ? (
          <span className="ow-details__path">
            <span className="ow-details__path-text ow-selectable">{row.value}</span>
            <IconButton icon="copy" label={t.copyPath} onClick={() => void copyPaths([detail.id])} />
          </span>
        ) : null
      }
    </Rows>
  );
}

function CameraFacts({ detail }: { detail: PhotoDetail }) {
  const rows = cameraRows(detail.camera);
  if (rows.length === 0) return <p className="ow-details__muted">{t.noCamera}</p>;
  return <Rows rows={rows} />;
}

function PlaceFacts({
  detail,
  disabledReason,
  saver,
  fields,
}: {
  detail: PhotoDetail;
  disabledReason: string | null;
  saver: InfoSaver;
  fields: readonly Field[];
}) {
  // Coordinates and Location are labels; Pick on map sets them (owner's
  // feedback, issue 208), and Place name is the one box. Location is the
  // city, state or province and country (owner's feedback on 0.2.2, issue 267).
  const { lat, lon } = detail.place;
  const located = lat !== null && lon !== null;
  const location = locationText(detail.place);
  const rows: FactRow[] = [
    { label: t.coordinates, value: located ? formatCoordinates(lat, lon) : t.noPlace },
    { label: t.location, value: located && location !== null ? location : t.noPlace },
  ];
  return (
    <>
      {fieldsIn(fields, "place").some((f) => f.id === "place_name") && (
        <LocationField detail={detail} disabledReason={disabledReason} saver={saver} />
      )}
      <PlaceOwnFields detail={detail} disabledReason={disabledReason} saver={saver} fields={fields} />
      <Rows rows={rows} />
      <div className="ow-details__actions">
        <PickPlaceButton photoId={detail.id} disabledReason={disabledReason} />
        {/* Show on map needs a place to show: GPS or a typed place with coordinates. */}
        {lat !== null && lon !== null && (
          <Tooltip text={t.showOnMapTooltip}>
            <Button icon="map" size="sm" onClick={() => showOnMap(detail.id)}>
              {t.showOnMap}
            </Button>
          </Tooltip>
        )}
      </div>
    </>
  );
}

function SectionBody({
  id,
  detail,
  disabledReason,
  saver,
}: {
  id: SectionId;
  detail: PhotoDetail;
  disabledReason: string | null;
  saver: InfoSaver;
}) {
  const typed = { detail, disabledReason, saver };
  const fields = useAlbumFields(detail.revision);
  const tagger = sectionTagger(id);
  if (tagger !== null) return <TaggerSection detail={detail} tagger={tagger} disabledReason={disabledReason} />;
  switch (id) {
    case "photo":
      return <PhotoFacts {...typed} />;
    case "camera":
      return <CameraFacts detail={detail} />;
    case "histogram":
      return <HistogramSection id={detail.id} thumbKey={detail.thumb_key} clipping={detail.clipping} />;
    case "place":
      return <PlaceFacts {...typed} fields={fields} />;
    case "people":
      return <><PeopleField {...typed} /><FaceList detail={detail} /></>;
    case "notes":
      return <NotesFields {...typed} fields={fields} />;
    case "exif":
      return <ExifFacts {...typed} />;
  }
}

/** How far the pointer moves before a press on a header becomes a drag, in CSS pixels. */
const DRAG_START = 4;

/** A drag of a section header in progress. */
interface Drag {
  id: SectionId;
  pointer: number;
  startY: number;
  /** Past `DRAG_START`: the header is being dragged, not just pressed. */
  moving: boolean;
  /** The slot it would drop into, among the sections shown. */
  slot: number;
}

/**
 * The sections of one photo in the owner's order, each movable by dragging
 * its header (a line shows where it will land), with its menu, or with
 * Alt+Up and Alt+Down on the focused header (docs/04-browsing.md,
 * "Sections").
 */
function SectionList({
  detail,
  disabledReason,
  sections,
  children,
}: {
  detail: PhotoDetail;
  disabledReason: string | null;
  sections: Sections;
  children(id: SectionId): ReactNode;
}) {
  const list = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const dragged = useRef(false);
  const refocus = useRef<SectionId | null>(null);
  const [said, setSaid] = useState("");
  // The photo's tagger sections the order lacks go at the end (issue 285).
  const order = withTaggers(sections.order, detail);
  const shown = order.filter((id) => sectionShown(id, detail));
  const header = (id: SectionId) =>
    [...(list.current?.querySelectorAll<HTMLElement>("[data-section]") ?? [])]
      .find((b) => b.dataset.section === id)
      ?.querySelector<HTMLElement>(".ow-details__toggle");

  // A moved header keeps focus: moving a node can blur it.
  useLayoutEffect(() => {
    const id = refocus.current;
    if (id === null) return;
    refocus.current = null;
    header(id)?.focus();
  }, [sections.order]);

  const save = (id: SectionId, next: SectionId[]) => {
    const now = next.filter((o) => sectionShown(o, detail));
    refocus.current = id;
    sections.setOrder(next);
    setSaid(t.movedTo(sectionTitle(id, detail), now.indexOf(id) + 1, now.length));
  };

  const slotAt = (y: number) => {
    const boxes = [...(list.current?.querySelectorAll<HTMLElement>("[data-section]") ?? [])];
    return dropSlot(
      boxes.map((b) => {
        const r = b.getBoundingClientRect();
        return r.top + r.height / 2;
      }),
      y,
    );
  };

  const movesFor = (id: SectionId): SectionMoves => {
    const at = shown.indexOf(id);
    const slot = drag?.moving === true && !dropChangesNothing(shown, drag.id, drag.slot) ? drag.slot : null;
    return {
      move: (step) => {
        const next = moveBy(order, shown, id, step);
        if (next === null) return false;
        save(id, next);
        return true;
      },
      canMove: (step) => moveBy(order, shown, id, step) !== null,
      reset: () => {
        refocus.current = id;
        sections.setOrder([...SECTION_IDS]);
      },
      isDefault: isDefaultOrder(order),
      dropLine: slot === at ? "before" : slot === shown.length && at === shown.length - 1 ? "after" : null,
      dragging: drag?.moving === true && drag.id === id,
      drag: {
        handlers: {
          onPointerDown: (e) => {
            dragged.current = false;
            if (e.button !== 0) return;
            e.currentTarget.setPointerCapture?.(e.pointerId);
            setDrag({ id, pointer: e.pointerId, startY: e.clientY, moving: false, slot: at });
          },
          onPointerMove: (e) => {
            if (drag === null || drag.pointer !== e.pointerId) return;
            const moving = drag.moving || Math.abs(e.clientY - drag.startY) >= DRAG_START;
            if (moving) setDrag({ ...drag, moving, slot: slotAt(e.clientY) });
          },
          onPointerUp: (e) => {
            // The click that ends a drag comes in the same task, if it
            // reaches a header at all (a moved section can lose it), so
            // the flag that swallows it never outlives this release.
            setTimeout(() => {
              dragged.current = false;
            }, 0);
            if (drag === null || drag.pointer !== e.pointerId) return;
            setDrag(null);
            if (!drag.moving) return;
            dragged.current = true;
            const end = slotAt(e.clientY);
            if (!dropChangesNothing(shown, drag.id, end)) save(drag.id, dropAt(order, shown, drag.id, end));
          },
          onPointerCancel: () => {
            dragged.current = false;
            setDrag(null);
          },
        },
        cancel: () => {
          if (drag?.moving !== true) return false;
          dragged.current = true;
          setDrag(null);
          return true;
        },
        swallowClick: () => {
          const was = dragged.current;
          dragged.current = false;
          return was;
        },
      },
    };
  };

  return (
    <div ref={list} className={`ow-details__sections${drag?.moving === true ? " ow-details__sections--dragging" : ""}`}>
      {shown.map((id) => {
        const section = {
          detail,
          id,
          title: sectionTitle(id, detail),
          open: sections.isOpen(id),
          onToggle: () => sections.toggle(id),
          moves: movesFor(id),
          children: children(id),
        };
        return id === "people" ? (
          <PeopleHeaderSection key={id} {...section} />
        ) : (
          <TaggerHeaderSection key={id} {...section} disabledReason={disabledReason} />
        );
      })}
      <p className="ow-visually-hidden" role="status">
        {said}
      </p>
    </div>
  );
}

/** The panel's body for one photo. Keyed by the photo, so its local state starts again for each. */
function Body({ detail, sections }: { detail: PhotoDetail; sections: Sections }) {
  const disabledReason = useAlbumStore((s) => (s.status === null ? null : viewOnlyReason(s.status)));
  const saver = useInfoSaver(detail.id);
  return (
    <div className="ow-details__body">
      <ScoreCard id={detail.id} revision={detail.revision} starred={detail.star} />
      {disabledReason !== null && <p className="ow-details__note">{t.viewOnlyNote}</p>}
      {saver.error !== null && <p className="ow-details__note ow-details__note--error">{saver.error}</p>}
      <SectionList detail={detail} disabledReason={disabledReason} sections={sections}>
        {(id) => <SectionBody id={id} detail={detail} disabledReason={disabledReason} saver={saver} />}
      </SectionList>
      <ManualBoxList detail={detail} />
    </div>
  );
}

export function DetailsPanel({ current, onNotFound, shared }: DetailsPanelProps) {
  const own = useDetail(shared === undefined ? (current?.id ?? null) : null, onNotFound);
  const { detail, error } = shared ?? own;
  const sections = useSections();

  if (current === null) {
    return (
      <aside className="ow-details" aria-label={t.region}>
        <p className="ow-details__empty">{t.noPhoto}</p>
      </aside>
    );
  }

  return (
    <aside className="ow-details" aria-label={t.region}>
      {detail !== null && <Body key={detail.id} detail={detail} sections={sections} />}
      {detail === null && error !== null && <p className="ow-details__empty">{t.couldNotRead}</p>}
    </aside>
  );
}
