import { useEffect, useState } from "react";
import type { TaggerTags } from "../../api/bindings/TaggerTags";
import { api, thumbUrl } from "../../api";
import type { Filter } from "../../api/bindings/Filter";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import type { PhotoTags } from "../../api/bindings/PhotoTags";
import type { TagKind } from "../../api/bindings/TagKind";
import { Button, IconButton, Tooltip } from "../../controls";
import { taggerSectionText as t } from "../../text/details";
import { taggingAction, useTaggingStore } from "../album/tagging";
import { openSettings, useSettingsOpen } from "../app/settingsOpen";
import { useGridStore } from "../grid";
import {
  FACES, FACES_TAGGER, groupOf, groupsOf, isShown, PERSON, showGroup, toggleGroup, useBoxOverlay, type BoxGroup, type BoxTarget,
} from "../preview/boxState";
import { Copyable } from "./copy";
import { busyKey, regenerate, useRegenerateStore } from "./regenerate";
import "./TaggerSection.css";

/**
 * Whether the current query filters by this label, across every tagger
 * (a `<tagger name>:value` filter is another filter). Both sides are lower
 * case.
 */
function filtering(filter: Filter, kind: TagKind, label: string): boolean {
  return (filter.tags ?? []).some(
    (f) => f.tagger === undefined && f.kind === kind && f.value.toLowerCase() === label.toLowerCase(),
  );
}

/** Adds the keyword or object filter, or takes it away. */
function toggleFilter(kind: TagKind, label: string): void {
  const grid = useGridStore.getState();
  const filter = grid.query.filter;
  const tags = filter.tags ?? [];
  const next = filtering(filter, kind, label)
    ? tags.filter((f) => !(f.tagger === undefined && f.kind === kind && f.value.toLowerCase() === label.toLowerCase()))
    : [...tags, { kind, value: label }];
  const out: Filter = { ...filter, tags: next };
  if (next.length === 0) delete out.tags;
  grid.setQuery({ ...grid.query, filter: out });
}

/** A chip that toggles a keyword or object filter. */
function boxEvents(target: BoxTarget) {
  return {
    onPointerEnter: () => useBoxOverlay.setState({ hover: target }),
    onPointerLeave: () => useBoxOverlay.setState({ hover: null }),
    onFocus: () => useBoxOverlay.setState({ focus: target }),
    onBlur: () => useBoxOverlay.setState({ focus: null }),
  };
}

export function TagChip({ kind, label, text, box }: { kind: TagKind; label: string; text: string; box?: BoxTarget }) {
  const on = useGridStore((s) => filtering(s.query.filter, kind, label));
  return (
    <Tooltip text={on ? t.filterOff : t.filterOn}>
      <button
        type="button"
        className={`ow-chip ow-chip--button ${on ? "ow-chip--active" : "ow-chip--plain"}`}
        {...(box === undefined ? {} : boxEvents(box))}
        aria-pressed={on}
        onClick={() => toggleFilter(kind, label)}
      >
        {text}
      </button>
    </Tooltip>
  );
}

/** The photo's tags: a Regenerate reply replaces them until a newer detail arrives. */
export function useShownTags(detail: PhotoDetail): PhotoTags | null {
  const reply = useRegenerateStore((s) => s.replies[detail.id]);
  return reply !== undefined && reply.revision >= detail.revision ? reply.tags : detail.tags;
}

interface TaggerSectionProps {
  detail: PhotoDetail;
  /** The tagger's id. */
  tagger: string;
  /** Why changes are off (view-only), or null. */
  disabledReason: string | null;
}

/** Which model made what a section shows; it is the hover text of the section's title (issue 354). */
export function madeBy(s: TaggerTags): string {
  return s.written_by === null ? t.modelUnknown : t.generatedBy(s.written_by);
}

/**
 * The small Regenerate beside a label. It writes a new sentence; with
 * `full`, or where there is no sentence, it runs the whole tagger again.
 */
export function RegenerateButton({ detail, section: s, disabledReason, full = s.description === null }: {
  detail: PhotoDetail;
  section: TaggerTags;
  /** Why changes are off (view-only), or null. */
  disabledReason: string | null;
  full?: boolean;
}) {
  const busy = useRegenerateStore((x) => x.busy.includes(busyKey(detail.id, s.id)));
  const unavailable = disabledReason ?? (s.can_regenerate ? null : t.regenerateUnavailable);
  return (
    <IconButton
      icon="rescan"
      className="ow-tagger__regenerate"
      label={busy ? t.regenerating : full ? t.regenerateTagsLabel : t.regenerateLabel}
      busy={busy}
      {...(unavailable === null ? {} : { disabledReason: unavailable })}
      onClick={() => void regenerate(detail.id, detail.revision, s.id, full)}
    />
  );
}

/** The eye beside a model's label: its boxes on the photo, on or off (issue 358). */
function BoxToggle({ detail, group, name }: { detail: PhotoDetail; group: BoxGroup; name: string }) {
  const tags = useShownTags(detail);
  const shown = useBoxOverlay((s) => isShown(s, group));
  if (!groupsOf(tags).has(group)) return null;
  const label =
    group === PERSON ? (shown ? t.hideDrawn : t.showDrawn)
    : group === FACES ? (shown ? t.hideFaces : t.showFaces)
    : (shown ? t.hideBoxes : t.showBoxes)(name);
  return (
    <IconButton
      icon={shown ? "eye" : "eye-off"}
      className="ow-tagger__boxes"
      label={label}
      pressed={shown}
      onClick={() => toggleGroup(group, tags)}
    />
  );
}

/** The eye of the faces, for the header of the People section: null when the photo has none to show (issue 359). */
export function usePeopleHeader(detail: PhotoDetail) {
  const tags = useShownTags(detail);
  if (!groupsOf(tags).has(FACES)) return null;
  return { hint: null, action: <BoxToggle detail={detail} group={FACES} name={t.faces} /> };
}

/** What a tagger section's header holds beside its title: null when there is nothing to make again or to show. */
export function useTaggerHeader(detail: PhotoDetail, tagger: string | null, disabledReason: string | null) {
  const tags = useShownTags(detail);
  const s = tags?.taggers.find((x) => x.id === tagger);
  if (s === undefined) return null;
  const group = s.id === FACES_TAGGER ? FACES : s.id;
  const made = s.description !== null || s.labels.length > 0 || s.objects.length > 0;
  if (!made && !groupsOf(tags).has(group)) return null;
  return {
    hint: made ? madeBy(s) : null,
    action: (
      <>
        <BoxToggle detail={detail} group={group} name={s.name} />
        {made && <RegenerateButton detail={detail} section={s} disabledReason={disabledReason} />}
      </>
    ),
  };
}

/**
 * One tagger's section of the details panel (docs/07-tagging.md, "A
 * section for each tagger"; issue 285): its description with Regenerate,
 * and its labels and objects as chips that filter the grid.
 */
export function TaggerSection({ detail, tagger, disabledReason }: TaggerSectionProps) {
  const notWorking = useTaggingStore((s) => s.progress?.not_working.includes(tagger) ?? false);
  const tags = useShownTags(detail);
  const s = tags?.taggers.find((x) => x.id === tagger);
  if (s === undefined) return null;

  const nothing = s.description === null && s.labels.length === 0 && s.objects.length === 0;
  return (
    <div className="ow-tagger">
      {notWorking && <p className="ow-tagger__error">{t.notWorking}</p>}
      {s.state === "failed" && (
        <p className="ow-tagger__error">
          <Tooltip text={s.error ?? t.couldNotLook}>
            <span tabIndex={0}>{t.couldNotLook}</span>
          </Tooltip>{" "}
          <button
            type="button"
            className="ow-tagger__link"
            onClick={() => void taggingAction(() => api().invoke("tagging_retry_failed"))}
          >
            {t.tryAgain}
          </button>
        </p>
      )}
      {s.state === "waiting" && nothing && <p className="ow-details__muted">{t.notLookedAt}</p>}
      {s.description !== null && (
        <Copyable label={t.description} text={s.description} block>
          <p className="ow-tagger__description">{s.description}</p>
        </Copyable>
      )}
      {/* Labels and objects share one row of chips (owner's feedback, issue 208). */}
      {s.labels.length + s.objects.length > 0 && (
        <div className="ow-tagger__chips">
          {s.labels.map((k) => (
            <TagChip key={`k:${k}`} kind="keyword" label={k} text={k}
              {...(s.regions?.some((r) => r.part && r.label === k) ? { box: { photo: detail.id, tagger, label: k } } : {})} />
          ))}
          {s.objects.map((o) => (
            <TagChip key={`o:${o.label}`} kind="object" label={o.label} text={t.count(o.label, o.count)}
              {...([...(s.regions ?? []), ...(tags?.manual_regions ?? []).filter((r) => r.source === tagger)].some((r) => r.label === o.label)
                || (o.label === "face" && tags?.faces?.some((r) => r.source === tagger)) ? { box: { photo: detail.id, tagger, label: o.label } } : {})} />
          ))}
          {s.description !== null && (
            <RegenerateButton detail={detail} section={s} disabledReason={disabledReason} full />
          )}
        </div>
      )}
      <ObjectBoxList detail={detail} tagger={s} />
      {s.state === "waiting" && !nothing && s.waiting_for !== null && (
        <p className="ow-details__muted">{t.waitingFor(s.waiting_for)}</p>
      )}
    </div>
  );
}

/** The keyboard equivalent of selecting a box on the photo. */
export function ObjectBoxList({ detail, tagger, eye }: {
  detail: PhotoDetail;
  tagger: Pick<TaggerTags, "id" | "regions">;
  /** The name of whose boxes an eye here shows or hides; none when its section's header has the eye. */
  eye?: string;
}) {
  const photo = detail.id;
  const tags = useShownTags(detail);
  const selected = useBoxOverlay((s) => s.selected);
  if (!tagger.regions?.length) return null;
  const parts = tagger.regions.every((r) => r.part);
  const faces = tagger.id === FACES;
  const list = (
    <details>
      <summary>{faces ? t.faces : parts ? t.parts : tagger.id === PERSON ? t.yourBoxes : t.boxes}</summary>
      <ul className="ow-region-list">
        {tagger.regions.map((region, index) => {
          const target = { photo, tagger: tagger.id, label: region.label, region: region.id };
          const aspect = region.w * detail.width / (region.h * detail.height);
          const position = (start: number, size: number) => size >= 1 ? "0%" : `${100 * start / (1 - size)}%`;
          return <li key={region.id}>
            {detail.thumb_key !== "" && Number.isFinite(aspect) && aspect > 0 && (
              <span className="ow-region-crop" aria-hidden="true" style={{
                width: Math.min(44, 44 * aspect),
                height: Math.min(44, 44 / aspect),
                backgroundImage: `url("${thumbUrl(detail.thumb_key, "s")}")`,
                backgroundSize: `${100 / region.w}% ${100 / region.h}%`,
                backgroundPosition: `${position(region.x, region.w)} ${position(region.y, region.h)}`,
              }} />
            )}
            <Button size="sm" {...boxEvents(target)}
              aria-pressed={selected?.photo === photo && selected.region === region.id}
              onClick={() => {
                showGroup(groupOf({ ...region, tagger: tagger.id }, tags), tags);
                useBoxOverlay.setState({ selected: target });
              }}>
              {faces ? region.label || t.unnamedFace(tagger.regions!.filter((r, i) => i <= index && r.label === "").length) : region.part ? t.partLabel(region.label, region.score) : t.boxLabel(region.label, index + 1, region.score)}
            </Button>
          </li>;
        })}
      </ul>
    </details>
  );
  if (eye === undefined || parts) return list;
  return (
    <div className="ow-region-group">
      {list}
      <BoxToggle detail={detail} group={tagger.id} name={eye} />
    </div>
  );
}

/** The way to Settings, until something finds faces (owner's feedback on 0.2.22, issue 354). */
function FindFacesHint() {
  const inSettings = useSettingsOpen((s) => s.open);
  const [off, setOff] = useState(false);
  // Read again when Settings closes: Faces may have been turned on there.
  useEffect(() => {
    if (inSettings) return;
    let live = true;
    api()
      .invoke("tagging_taggers")
      .then((list) => {
        if (live) setOff(!list.taggers.some((x) => x.method === "find_faces"));
      })
      .catch(() => {
        // Without the list the line stays away.
      });
    return () => {
      live = false;
    };
  }, [inSettings]);
  if (!off) return null;
  return (
    <p className="ow-details__muted">
      {t.findFaces}{" "}
      <button type="button" className="ow-tagger__link" onClick={() => openSettings("tagging")}>
        {t.findFacesLink}
      </button>
    </p>
  );
}

/** Where the faces in the photo are: the named ones, then those with no name yet. */
export function FaceList({ detail, eye = false }: {
  detail: PhotoDetail;
  /** The eye goes here, where there is no header for it: the viewer. */
  eye?: boolean;
}) {
  const tags = useShownTags(detail);
  const faces = tags?.faces;
  if (!faces?.length) return <FindFacesHint />;
  return <ObjectBoxList detail={detail} tagger={{ id: FACES, regions: faces }} {...(eye ? { eye: t.faces } : {})} />;
}

export function ManualBoxList({ detail }: { detail: PhotoDetail }) {
  const tags = useShownTags(detail);
  if (!tags?.manual_regions?.length) return null;
  return <ObjectBoxList detail={detail} tagger={{ id: PERSON, regions: tags.manual_regions }} eye={t.yourBoxes} />;
}
