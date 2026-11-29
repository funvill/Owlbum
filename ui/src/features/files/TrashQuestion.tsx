import { useState } from "react";
import { create } from "zustand";
import type { TrashQuestion as Question } from "../../api/bindings/TrashQuestion";
import { Button, Checkbox, Dialog } from "../../controls";
import { filesText } from "../../text/files";
import { useSettingsStore } from "../app/settings";

interface Asking {
  question: Question | null;
  answer: ((yes: boolean) => void) | null;
}

const useAsking = create<Asking>(() => ({ question: null, answer: null }));

/**
 * Shows Rust's trash question and answers true when the user chose to
 * move. A question still open is answered no first. Once the user ticked
 * "Don't ask me again" (`trash.ask` false; owner's feedback on 0.2.0,
 * issue 236) it answers true without showing anything.
 */
export function askTrash(question: Question): Promise<boolean> {
  if (useSettingsStore.getState().settings?.["trash.ask"] === false) return Promise.resolve(true);
  useAsking.getState().answer?.(false);
  return new Promise((resolve) => useAsking.setState({ question, answer: resolve }));
}

/** Closes the question without moving anything (tests). */
export function resetTrashQuestion(): void {
  useAsking.getState().answer?.(false);
  useAsking.setState({ question: null, answer: null });
}

function answer(yes: boolean): void {
  const { answer: reply } = useAsking.getState();
  useAsking.setState({ question: null, answer: null });
  reply?.(yes);
}

/**
 * The question before moving photos to the Recycle Bin or Trash
 * (docs/06-editing-and-file-actions.md, "Move to the Recycle Bin or
 * Trash"): an alert dialog whose default button is Cancel, so Enter and
 * Esc both keep the photos. Its words come from Rust's `file_trash_ask`.
 */
export function TrashQuestion() {
  const question = useAsking((s) => s.question);
  const [never, setNever] = useState(false);
  const reply = (yes: boolean) => {
    const keep = yes && never;
    setNever(false);
    answer(yes);
    // Settings > General "Ask before moving photos to the bin" turns it back on.
    if (keep) void useSettingsStore.getState().update({ "trash.ask": false });
  };
  return (
    <Dialog
      open={question !== null}
      alert
      size="sm"
      title={question?.message ?? ""}
      onClose={() => reply(false)}
      actions={
        <>
          <Button data-autofocus onClick={() => reply(false)}>
            {filesText.trashCancel}
          </Button>
          <Button danger onClick={() => reply(true)}>
            {question?.button}
          </Button>
        </>
      }
    >
      <p>{question?.detail}</p>
      <Checkbox label={filesText.trashNever} checked={never} onChange={setNever} />
    </Dialog>
  );
}
