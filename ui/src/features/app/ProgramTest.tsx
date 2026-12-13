import { useState } from "react";
import { api, toAppError } from "../../api";
import type { ProgramReply } from "../../api/bindings/ProgramReply";
import type { TaggerDraft } from "../../api/bindings/TaggerDraft";
import { Button } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import { useGridStore } from "../grid/store";

interface ProgramTestProps {
  /** The Local program to test, or null when the form has a problem to show first. */
  draft: () => TaggerDraft | null;
  /** The button's name when the visible "Test on this photo" is not enough (a row). */
  label?: string;
}

/**
 * "Test on this photo" for a Local program tagger (docs/07-tagging.md,
 * "Local program"; issue 286): runs the program, as given and not yet
 * saved, on the current photo, and shows its reply or why there is none.
 * Nothing is written to the album.
 */
export function ProgramTest({ draft, label }: ProgramTestProps) {
  const w = t.program;
  const [busy, setBusy] = useState(false);
  const [reply, setReply] = useState<ProgramReply | null>(null);
  const [error, setError] = useState<string | null>(null);

  const run = async () => {
    if (busy) return;
    const d = draft();
    setReply(null);
    setError(null);
    if (d === null) return;
    const current = useGridStore.getState().current;
    if (current === null) {
      setError(w.noPhoto);
      return;
    }
    setBusy(true);
    try {
      setReply(await api().invoke("tagging_program_test", { id: current.id, tagger: d }));
    } catch (e) {
      setError(toAppError(e).message);
    }
    setBusy(false);
  };

  return (
    <div className="ow-tagging-settings__test">
      <div>
        <Button size="sm" busy={busy} onClick={() => void run()} {...(label !== undefined ? { "aria-label": label } : {})}>
          {busy ? w.testing : w.test}
        </Button>
      </div>
      <div role="status">
        {reply !== null && (
          <dl className="ow-settings__note">
            <dt>{w.replyText}</dt>
            <dd>{reply.text ?? w.noText}</dd>
            <dt>{w.replyLabels}</dt>
            <dd>{reply.labels.length === 0 ? w.noLabels : reply.labels.map((l) => w.label(l.label, l.score)).join(", ")}</dd>
            {reply.regions?.length ? <>
              <dt>{w.replyBoxes}</dt>
              <dd>{reply.regions.length}</dd>
            </> : null}
          </dl>
        )}
        {error !== null && <p className="ow-tagging-settings__error">{error}</p>}
      </div>
    </div>
  );
}
