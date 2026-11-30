import { Button, Dialog } from "../../controls";
import { editText as t } from "../../text/edit";
import { discardChanges, keepEditing, useEditStore } from "./mode";

/**
 * "Discard your changes to this photo?" (owner's feedback, issue 278;
 * docs/06, "Ending edit mode"), asked by `leaveEdit` when the draft has
 * changes. Keep editing is the safe answer and has focus; Esc, the x and
 * the backdrop answer it too. Discard ends edit mode without the changes.
 */
export function DiscardQuestion() {
  const open = useEditStore((s) => s.asking);
  // Back on the stage, so Enter means Done again, not the button that asked.
  const keep = () => {
    keepEditing();
    requestAnimationFrame(() => document.querySelector<HTMLElement>(".ow-edit__stage")?.focus());
  };
  return (
    <Dialog
      open={open}
      size="sm"
      title={t.discardAskTitle}
      onClose={keep}
      actions={
        <>
          <Button onClick={discardChanges}>{t.discardAskDiscard}</Button>
          <Button kind="primary" data-autofocus onClick={keep}>
            {t.discardAskKeep}
          </Button>
        </>
      }
    >
      <p>{t.discardAskText}</p>
    </Dialog>
  );
}
