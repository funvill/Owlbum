import { useEffect, useId, useRef, useState } from "react";
import { api, toAppError } from "../../api";
import type { ModelInfo } from "../../api/bindings/ModelInfo";
import { Button } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import { Facts } from "./JobCard";
import { LicenceNote } from "./LicenceNote";
import type { Choice, JobId } from "./jobs";

interface ChooseModelProps {
  job: JobId;
  /** The job's name, or the tagger's when it is set up already. */
  name: string;
  choices: Choice[];
  /** The key of the model in use, or chosen on the card. */
  current: string | null;
  /** The tagger is set up: another model tags its photos again. */
  existing: boolean;
  photos: number | null;
  onUse: (c: Choice) => void;
  onCancel: () => void;
  /** A model was added from a folder on this computer (issue 310). */
  onAdded: (m: ModelInfo) => void;
}

/**
 * Change model (docs/07-tagging.md, "Settings → Photo tagging"; issue 329):
 * only the models that can do the job, each with its size, time and licence,
 * one of them recommended. It takes the page's place until Use or Cancel.
 */
export function ChooseModel({ job, name, choices, current, existing, photos, onUse, onCancel, onAdded }: ChooseModelProps) {
  const w = t.jobs.choose;
  const id = useId();
  const box = useRef<HTMLElement>(null);
  const [picked, setPicked] = useState(current ?? choices.find((c) => c.recommended)?.key ?? "");
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const choice = choices.find((c) => c.key === picked) ?? choices[0];

  useEffect(() => {
    box.current?.querySelector<HTMLElement>("input:checked, input")?.focus();
  }, []);

  const addFolder = async () => {
    setAdding(true);
    setError(null);
    try {
      const added = await api().invoke("tagging_custom_add_folder");
      if (added !== null) {
        onAdded(added);
        setPicked(added.id);
      }
    } catch (e) {
      setError(toAppError(e).message);
    } finally {
      setAdding(false);
    }
  };

  return (
    <section
      ref={box}
      className="ow-tagging-settings__part ow-jobs"
      aria-labelledby={`${id}-title`}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        // Back to the jobs; Settings stays open.
        e.stopPropagation();
        onCancel();
      }}
    >
      <h3 id={`${id}-title`} className="ow-jobs__title">
        {w.title(name)}
      </h3>
      <p className="ow-settings__note">{w.note(name)}</p>
      <div role="radiogroup" aria-label={w.models} className="ow-jobs__cards">
        {choices.map((c, i) => {
          const chosen = c.key === choice?.key;
          return (
            <div key={c.key} className={chosen ? "ow-jobs__card ow-jobs__card--chosen" : "ow-jobs__card"}>
              <label className="ow-check ow-check--radio">
                <span className="ow-check__box">
                  <input
                    type="radio"
                    className="ow-check__input"
                    name={id}
                    checked={chosen}
                    aria-labelledby={`${id}-${i}-label`}
                    aria-describedby={`${id}-${i}-note ${id}-${i}-facts`}
                    onChange={() => setPicked(c.key)}
                  />
                  <span className="ow-check__dot" />
                </span>
                <span className="ow-check__text">
                  <span id={`${id}-${i}-label`} className="ow-jobs__head">
                    <strong>{c.label}</strong>
                    {c.recommended && <span className="ow-jobs__badge">{t.jobs.recommended}</span>}
                    {existing && c.key === current && <span className="ow-jobs__badge ow-jobs__badge--quiet">{w.inUse}</span>}
                  </span>
                  <span id={`${id}-${i}-note`}>{c.note}</span>
                </span>
              </label>
              {/* Outside the label: the licence is a link of its own. */}
              <p id={`${id}-${i}-facts`} className="ow-settings__note ow-jobs__facts">
                <Facts choice={c} photos={photos} />
              </p>
            </div>
          );
        })}
      </div>
      {job === "birds" && (
        <div className="ow-jobs__card">
          <h4 className="ow-jobs__name">{w.own}</h4>
          <p>{w.ownNote}</p>
          <p className="ow-settings__note">
            <LicenceNote licence="cc-by-nc-4.0" repo="timm/eva02_large_patch14_clip_336.merged2b_ft_inat21" />
          </p>
          <div className="ow-tagging-settings__find">
            <Button size="sm" onClick={() => void api().invoke("app_open_manual")}>
              {t.add.openManual}
            </Button>
            <Button size="sm" busy={adding} onClick={() => void addFolder()}>
              {t.add.addFolder}
            </Button>
          </div>
        </div>
      )}
      {job === "descriptions" && <p className="ow-settings__note">{w.program}</p>}
      {error !== null && (
        <p className="ow-tagging-settings__error" role="alert">
          {error}
        </p>
      )}
      <div className="ow-jobs__foot">
        <p className="ow-settings__note">{existing ? w.again : ""}</p>
        <div className="ow-tagging-settings__actions">
          <Button onClick={onCancel}>{t.cancel}</Button>
          {choice !== undefined && (
            <Button kind="primary" onClick={() => onUse(choice)}>
              {w.use(choice.label)}
            </Button>
          )}
        </div>
      </div>
    </section>
  );
}
