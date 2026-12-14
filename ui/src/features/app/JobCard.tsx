import { useId } from "react";
import { Button, Chip } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import { LicenceNote } from "./LicenceNote";
import { toDownload, type Choice, type JobId } from "./jobs";
import { modelSize, modelSpeed } from "./taggers";

interface FactsProps {
  choice: Choice;
  /** Photos in the open album; null when none is open. */
  photos: number | null;
}

/** "156 MB · estimate: 4 min for this album's 2,140 photos · MIT licence". */
export function Facts({ choice, photos }: FactsProps) {
  const w = t.jobs;
  const size = modelSize(choice.bytes);
  const time =
    choice.seconds === null
      ? w.notMeasured
      : photos !== null && photos > 0
        ? w.estimate(choice.seconds * photos, photos)
        : modelSpeed(choice.seconds);
  return (
    <>
      <span>{toDownload(choice) ? w.size(size) : w.downloaded(size)}</span>
      {" · "}
      <span>{time}</span>
      {" · "}
      <LicenceNote licence={choice.licence} repo={choice.repo} />
    </>
  );
}

interface JobCardProps {
  job: JobId;
  recommended: boolean;
  /** The model it would use. */
  choice: Choice;
  photos: number | null;
  busy: boolean;
  onGet: () => void;
  onChange: () => void;
}

/**
 * A job that is not set up yet (docs/07-tagging.md, "Settings → Photo
 * tagging"; issue 329): what it tells about a photo, examples, what its
 * model costs, and Get, which downloads the model and starts tagging.
 */
export function JobCard({ job, recommended, choice, photos, busy, onGet, onChange }: JobCardProps) {
  const w = t.jobs;
  const id = useId();
  const { label, note, examples } = w.job[job];
  const get = toDownload(choice);
  return (
    <li className="ow-jobs__card" aria-labelledby={`${id}-name`}>
      <div className="ow-jobs__head">
        <h5 id={`${id}-name`} className="ow-jobs__name">
          {label}
        </h5>
        {recommended && <span className="ow-jobs__badge">{w.recommended}</span>}
      </div>
      <p>
        {/* Birds and animals promises only what the model chosen can name. */}
        {job !== "birds" ? note : choice.recommended ? `${note} ${w.birdsOnly}` : choice.note}
      </p>
      {(job !== "birds" || choice.recommended) && (
        <div className="ow-jobs__examples">
          <span className="ow-settings__note">{w.examples}</span>
          {examples.map((e) => (
            <Chip key={e} label={e} />
          ))}
        </div>
      )}
      {choice.slowStart && <p className="ow-settings__note">{w.slowStart}</p>}
      {(job === "objects" || job === "faces") && <p className="ow-settings__note">{choice.note}</p>}
      <div className="ow-jobs__foot">
        <p className="ow-settings__note">
          <span>{choice.label}</span>
          {" · "}
          <Facts choice={choice} photos={photos} />
          {" · "}
          <button type="button" className="ow-jobs__link" data-change={job} aria-label={w.changeLabel(label, choice.label)} onClick={onChange}>
            {w.change}
          </button>
        </p>
        <Button busy={busy} aria-label={get ? w.getLabel(label, choice.label) : w.startLabel(label, choice.label)} onClick={onGet}>
          {get ? w.get : w.start}
        </Button>
      </div>
    </li>
  );
}
