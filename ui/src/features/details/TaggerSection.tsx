import type { TaggerTags } from "../../api/bindings/TaggerTags";
import { useState } from "react";
import { api, thumbUrl } from "../../api";
import type { Filter } from "../../api/bindings/Filter";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import type { PhotoTags } from "../../api/bindings/PhotoTags";
import type { TagKind } from "../../api/bindings/TagKind";
import { Button, Dialog, Tooltip } from "../../controls";
import { taggerSectionText as t } from "../../text/details";
import { taggingAction, useTaggingStore } from "../album/tagging";
import { useGridStore } from "../grid";
import { FACES, useBoxOverlay, type BoxTarget } from "../preview/boxState";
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

/**
 * One tagger's section of the details panel (docs/07-tagging.md, "A
 * section for each tagger"; issue 285): its description with Regenerate,
 * and its labels and objects as chips that filter the grid.
 */
export function TaggerSection({ detail, tagger, disabledReason }: TaggerSectionProps) {
  const [info, setInfo] = useState(false);
  const notWorking = useTaggingStore((s) => s.progress?.not_working.includes(tagger) ?? false);
  const busy = useRegenerateStore((s) => s.busy.includes(busyKey(detail.id, tagger)));
  const tags = useShownTags(detail);
  const s = tags?.taggers.find((x) => x.id === tagger);
  if (s === undefined) return null;

  const nothing = s.description === null && s.labels.length === 0 && s.objects.length === 0;
  const writer = s.written_by;
  const unavailable = disabledReason ?? (s.can_regenerate ? null : t.regenerateUnavailable);
  return (
    <div className="ow-tagger">
      {!nothing && <Button size="sm" aria-label={t.infoLabel(s.name)} aria-haspopup="dialog" onClick={() => setInfo(true)}>{t.info}</Button>}
      <Dialog open={info} title={t.infoTitle} onClose={() => setInfo(false)}>
        <p>{writer === null ? t.modelUnknown : t.generatedBy(writer)}</p>
        <p className="ow-details__muted">{t.storedModel}</p>
      </Dialog>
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
          <Tooltip text={t.writtenBy(writer ?? "")}>
            <p className="ow-tagger__description" tabIndex={0}>
              {s.description}
            </p>
          </Tooltip>
        </Copyable>
      )}
      {s.description !== null && (
        <div>
          {unavailable !== null ? (
            <Button size="sm" icon="rescan" aria-label={t.regenerateLabel} disabledReason={unavailable}>
              {t.regenerate}
            </Button>
          ) : (
            <Tooltip text={t.regenerateTooltip}>
              <Button
                size="sm"
                icon="rescan"
                aria-label={t.regenerateLabel}
                busy={busy}
                onClick={() => void regenerate(detail.id, detail.revision, tagger)}
              >
                {busy ? t.regenerating : t.regenerate}
              </Button>
            </Tooltip>
          )}
        </div>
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
              {...(s.regions?.some((r) => r.label === o.label) ? { box: { photo: detail.id, tagger, label: o.label } } : {})} />
          ))}
        </div>
      )}
      {s.labels.length + s.objects.length > 0 && (
        <Tooltip text={unavailable ?? t.regenerateTagsTooltip}>
          <Button size="sm" icon="rescan" aria-label={t.regenerateTagsLabel} busy={busy}
            {...(unavailable === null ? {} : { disabledReason: unavailable })}
            onClick={() => void regenerate(detail.id, detail.revision, tagger, true)}>
            {busy ? t.regenerating : t.regenerate}
          </Button>
        </Tooltip>
      )}
      <ObjectBoxList detail={detail} tagger={s} />
      {s.state === "waiting" && !nothing && s.waiting_for !== null && (
        <p className="ow-details__muted">{t.waitingFor(s.waiting_for)}</p>
      )}
    </div>
  );
}

/** The keyboard equivalent of selecting a box on the photo. */
export function ObjectBoxList({ detail, tagger }: { detail: PhotoDetail; tagger: Pick<TaggerTags, "id" | "regions"> }) {
  const photo = detail.id;
  const selected = useBoxOverlay((s) => s.selected);
  if (!tagger.regions?.length) return null;
  const parts = tagger.regions.every((r) => r.part);
  const faces = tagger.id === FACES;
  return (
    <details>
      <summary>{faces ? t.faces : parts ? t.parts : tagger.id === "person" ? t.yourBoxes : t.boxes}</summary>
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
              onClick={() => useBoxOverlay.setState({ visible: true, selected: target })}>
              {faces ? region.label : region.part ? t.partLabel(region.label, region.score) : t.boxLabel(region.label, index + 1, region.score)}
            </Button>
          </li>;
        })}
      </ul>
    </details>
  );
}

/** Where the photo's People are, when the file says so. */
export function FaceList({ detail }: { detail: PhotoDetail }) {
  const faces = useShownTags(detail)?.faces;
  if (!faces?.length) return null;
  return <ObjectBoxList detail={detail} tagger={{ id: FACES, regions: faces }} />;
}

export function ManualBoxList({ detail }: { detail: PhotoDetail }) {
  const tags = useShownTags(detail);
  if (!tags?.manual_regions?.length) return null;
  return <ObjectBoxList detail={detail} tagger={{ id: "person", regions: tags.manual_regions }} />;
}
