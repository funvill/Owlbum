import { Fragment } from "react";
import { api, toAppError } from "../../api";
import { showToast } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import "./TaggingSettings.css";

/** What Rust writes for a folder with no licence line (`LICENCE_NOT_STATED`). */
const NOT_STATED = "Not stated";

/** The licence's name as people write it: Hugging Face gives "mit" and "cc-by-nc-4.0". */
export function licenceName(licence: string | null): string | null {
  const name = licence?.trim() ?? "";
  if (name === "" || name === NOT_STATED) return null;
  if (/^(mit|isc|cc0?-|a?gpl-|lgpl-|mpl-|bsd-)/i.test(name)) return name.toUpperCase().replace("CLAUSE", "Clause");
  return name.replace(/^apache-/i, "Apache-");
}

/** True for a licence that does not allow commercial use. */
export function nonCommercial(licence: string | null): boolean {
  return /(^|[-_ ])nc([-_ ]|$)|non-?commercial/i.test(licence ?? "");
}

interface LicenceNoteProps {
  /** As the catalogue or the repository states it; null when it states none. */
  licence: string | null;
  /** The model's repository, for a licence whose text Owlbum does not know. */
  repo: string;
}

/**
 * A model's licence where the model is downloaded or chosen (the owner's
 * decision on issue 329): its name, which opens its text in the browser, and
 * "not for commercial use" in words when that is so. Rust makes the address.
 */
export function LicenceNote({ licence, repo }: LicenceNoteProps) {
  // A model of two parts has a licence for each: "MIT AND Apache-2.0".
  const parts = licence?.split(" AND ") ?? [];
  if (parts.length < 2) return <OneLicence licence={licence} repo={repo} />;
  return (
    <span>
      {parts.map((part, i) => (
        <Fragment key={part}>
          {i > 0 && ", "}
          <OneLicence licence={part} repo={repo} />
        </Fragment>
      ))}
    </span>
  );
}

function OneLicence({ licence, repo }: LicenceNoteProps) {
  const w = t.licence;
  const name = licenceName(licence);
  if (licence === null || name === null) return <span>{w.notStated}</span>;
  const open = () => {
    api()
      .invoke("tagging_licence_open", { licence, repo })
      .catch((e: unknown) => showToast({ kind: "error", message: toAppError(e).message }));
  };
  return (
    <span>
      <button type="button" className="ow-jobs__link" onClick={open}>
        {w.named(name)}
        <span className="ow-visually-hidden"> ({w.opens})</span>
      </button>
      {nonCommercial(licence) && <strong>, {w.nonCommercial}</strong>}
    </span>
  );
}
