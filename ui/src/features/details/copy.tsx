// The details panel's copy buttons (docs/04-browsing.md, "The details
// panel"; owner's feedback on 0.2.2, issue 263). The panel's text cannot
// be selected, so each value row and the description carry a small copy
// button that puts that one value on the clipboard. The panel-wide Copy
// button (issue 183) was taken out on the same feedback.

import type { ReactNode } from "react";
import { api, toAppError } from "../../api";
import { IconButton } from "../../controls";
import { showToast } from "../../controls/toastQueue";
import { detailsText as t } from "../../text/details";

/** Puts one value on the clipboard with `file_copy_text`, with a toast either way. */
async function copyValue(label: string, text: string): Promise<void> {
  try {
    await api().invoke("file_copy_text", { content: text });
    showToast({ kind: "success", message: t.copiedValue(label) });
  } catch (e) {
    showToast({ kind: "error", message: toAppError(e).message });
  }
}

/**
 * A value with its copy button after it. The button shows while the
 * pointer is over the row or focus is inside it. `block` wraps a block
 * such as a paragraph.
 */
export function Copyable({
  label,
  text,
  block = false,
  children,
}: {
  label: string;
  text: string;
  block?: boolean;
  children?: ReactNode;
}) {
  const Wrap = block ? "div" : "span";
  return (
    <Wrap className="ow-details__copyable">
      <Wrap className="ow-details__copy-text">{children ?? text}</Wrap>
      <IconButton
        icon="copy"
        label={t.copyValue(label)}
        className="ow-details__copy"
        onClick={() => void copyValue(label, text)}
      />
    </Wrap>
  );
}
