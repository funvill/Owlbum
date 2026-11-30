// Edit mode's Presets section (docs/06-editing-and-file-actions.md,
// "Presets"; issue 255): swatches tiled in rows that wrap, built-in presets
// first, then the owner's, each as wide as the grid's thumbnails (issue
// 278). Each swatch is the photo's thumbnail (small, or medium above
// MEDIUM_FROM) drawn through that preset's whole-frame plan (one
// `edit_preset_plans` call for all).
// Clicking one sets the draft's colour and tone; Cancel undoes it as any
// other change. Save as preset… keeps the draft's colour and tone under a
// name, in the app settings; the owner's presets have a small menu with
// Rename… and Delete.

import { useEffect, useState, type CSSProperties, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent as ReactMouseEvent } from "react";
import { api, thumbUrl } from "../../api";
import type { EditPlan } from "../../api/bindings/EditPlan";
import { Button, Dialog, MenuButton, TextField } from "../../controls";
import { editText } from "../../text/edit";
import { useGridStore } from "../grid";
import { EditedImage } from "./EditedImage";
import { EditSection } from "./EditSection";
import { setLook, useEditStore } from "./mode";
import { deleteOwnPreset, nameProblem, ownPreset, renameOwnPreset, saveOwnPreset, usePresets, type Preset } from "./presets";
import "./PresetsSection.css";

const t = editText.presets;

/** Above this width a swatch draws the medium thumbnail, not the small one. */
export const MEDIUM_FROM = 160;

/** The widest swatch, so one still fits the edit column at its narrowest (360 px). */
export const SWATCH_MAX = 300;

/** A swatch's picture box, in CSS pixels: the thumbnail size (at most SWATCH_MAX), 4:3. */
export function swatchSize(thumbSize: number): { w: number; h: number } {
  const w = Math.min(thumbSize, SWATCH_MAX);
  return { w, h: Math.round((w * 3) / 4) };
}

/** The swatches' plans, in list order; null until they arrive. */
function useSwatchPlans(presets: Preset[] | null): (EditPlan | null)[] {
  const photoId = useEditStore((s) => s.photoId);
  const [plans, setPlans] = useState<(EditPlan | null)[]>([]);
  const looks = presets === null ? null : JSON.stringify(presets.map((p) => p.look));
  useEffect(() => {
    if (photoId === null || looks === null) return;
    let live = true;
    api()
      .invoke("edit_preset_plans", { photo_id: photoId, looks: JSON.parse(looks) })
      .then(
        (answer) => {
          if (live) setPlans(answer);
        },
        () => {},
      );
    return () => {
      live = false;
    };
  }, [photoId, looks]);
  return plans;
}

/** The name dialog: Save as preset, or Rename. */
type Naming = { kind: "save" } | { kind: "rename"; from: string };

/**
 * The Presets section of the edit panel, with the swatch width in
 * `--_swatch` for its layout.
 */
export function PresetsSection() {
  const thumbSize = useGridStore((s) => s.thumbSize);
  return (
    <EditSection id="presets" title={t.section} style={{ "--_swatch": `${swatchSize(thumbSize).w}px` } as CSSProperties}>
      <PresetsBody />
    </EditSection>
  );
}

function PresetsBody() {
  const presets = usePresets();
  const plans = useSwatchPlans(presets);
  const thumbKey = useEditStore((s) => s.thumbKey);
  const thumbSize = useGridStore((s) => s.thumbSize);
  const [naming, setNaming] = useState<Naming | null>(null);
  const { w, h } = swatchSize(thumbSize);
  const src = thumbUrl(thumbKey, w > MEDIUM_FROM ? "m" : "s");

  return (
    <div className="ow-presets" role="group" aria-label={t.section}>
      <div className="ow-presets__list">
        {presets?.map((p, i) => (
          <div key={p.key} className="ow-presets__item">
            <button
              type="button"
              className="ow-presets__swatch"
              aria-label={t.apply(p.name)}
              title={p.name}
              onClick={() => setLook(p.look.colour, p.look.tone)}
            >
              <span className="ow-presets__picture" style={{ width: w, height: h }}>
                {plans[i] != null && <EditedImage plan={plans[i]} src={src} boxW={w} boxH={h} fit="cover" />}
              </span>
              <span className="ow-presets__name">{p.name}</span>
            </button>
            {p.own && (
              <span className="ow-presets__more">
                <MenuButton
                  label={t.more(p.name)}
                  icon="more"
                  entries={[
                    { id: "rename", label: t.rename, onSelect: () => setNaming({ kind: "rename", from: p.name }) },
                    { id: "delete", label: t.remove, danger: true, onSelect: () => void deleteOwnPreset(p.name) },
                  ]}
                />
              </span>
            )}
          </div>
        ))}
      </div>
      <div className="ow-presets__save">
        <Button size="sm" icon="plus" onClick={() => setNaming({ kind: "save" })}>
          {t.save}
        </Button>
      </div>
      {naming !== null && <NameDialog naming={naming} onClose={() => setNaming(null)} />}
    </div>
  );
}

/** Stops a click inside the dialog reaching the toolbar, which would move focus to the stage. */
const keep = (e: ReactMouseEvent) => e.stopPropagation();

function NameDialog({ naming, onClose }: { naming: Naming; onClose: () => void }) {
  const [name, setName] = useState(naming.kind === "rename" ? naming.from : "");
  const [tried, setTried] = useState(false);
  const [replacing, setReplacing] = useState(false);
  const problem = nameProblem(name);
  const clash = (() => {
    const found = ownPreset(name);
    return found !== undefined && !(naming.kind === "rename" && found.name === naming.from) ? found.name : null;
  })();

  const submit = async (replace: boolean) => {
    setTried(true);
    if (problem !== null) return;
    if (clash !== null && !replace) {
      setReplacing(true);
      return;
    }
    const ok =
      naming.kind === "save"
        ? await saveOwnPreset(name, useEditStore.getState().draft)
        : await renameOwnPreset(naming.from, name);
    if (ok) onClose();
  };
  const onKeyDown = (e: ReactKeyboardEvent<HTMLInputElement>) => {
    // Esc and Tab are the dialog's own; any other key stays in the field,
    // and Enter saves here, never reaching edit mode's Done.
    if (e.key === "Escape" || e.key === "Tab") return;
    e.stopPropagation();
    if (e.key === "Enter") {
      e.preventDefault();
      void submit(false);
    }
  };

  return (
    <span onClick={keep}>
      <Dialog
        // A new dialog for the question, so its focus starts on Cancel.
        key={replacing ? "replace" : "name"}
        open
        title={naming.kind === "save" ? t.saveTitle : t.renameTitle}
        onClose={onClose}
        dirty={name.trim() !== ""}
        actions={
          replacing ? (
            <>
              <Button data-autofocus onClick={() => setReplacing(false)}>
                {t.cancel}
              </Button>
              <Button danger onClick={() => void submit(true)}>
                {t.replace}
              </Button>
            </>
          ) : (
            <>
              <Button onClick={onClose}>{t.cancel}</Button>
              <Button kind="primary" onClick={() => void submit(false)}>
                {naming.kind === "save" ? t.saveButton : t.renameButton}
              </Button>
            </>
          )
        }
      >
        {replacing && clash !== null ? (
          <p>{t.exists(clash)}</p>
        ) : (
          <TextField
            label={t.name}
            value={name}
            maxLength={NAME_INPUT_MAX}
            error={tried && problem !== null ? problem : undefined}
            onChange={(v) => {
              setName(v);
              setTried(false);
            }}
            onKeyDown={onKeyDown}
          />
        )}
      </Dialog>
    </span>
  );
}

/** The field takes a little more than a name may hold, so a too-long name is said, not cut. */
const NAME_INPUT_MAX = 80;
