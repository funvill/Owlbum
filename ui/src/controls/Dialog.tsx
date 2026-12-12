import { createContext, useContext, useLayoutEffect, useId, useRef, type KeyboardEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { controlsText } from "../text/controls";
import { IconButton } from "./Button";
import { focusableIn } from "./focus";
import { layerRoot } from "./layers";
import "./Dialog.css";

const DialogDepth = createContext(0);
const dialogs: { layer: HTMLElement; opener: HTMLElement | null; depth: number }[] = [];
let background: HTMLElement[] = [];

function updateLayers() {
  dialogs.forEach(({ layer }, i) => {
    const covered = i !== dialogs.length - 1;
    layer.toggleAttribute("inert", covered);
    if (covered) layer.setAttribute("aria-hidden", "true");
    else layer.removeAttribute("aria-hidden");
    layer.style.zIndex = `calc(var(--z-dialog) + ${i})`;
  });
}

interface DialogProps {
  open: boolean;
  title: string;
  onClose: () => void;
  children: ReactNode;
  /** The row of buttons at the bottom right, primary last. */
  actions?: ReactNode;
  size?: "sm" | "wide" | "xl" | "settings";
  /** Only asks to confirm a deletion: an alert dialog. */
  alert?: boolean;
  /** Holds unsaved input: a click on the backdrop does not close it. */
  dirty?: boolean;
}

/**
 * A modal dialog in the layer root. Focus starts on the button marked
 * `data-autofocus` (the safest one), else on its first control. It keeps focus inside, makes the rest
 * of the page inert, closes on Escape, its x, or a click on the backdrop
 * (unless it holds unsaved input), and returns focus to what opened it.
 * docs/09-visual-design.md, "Dialogs" and "Accessibility baseline".
 */
export function Dialog(props: DialogProps) {
  if (!props.open) return null;
  return createPortal(<OpenDialog {...props} />, layerRoot());
}

function OpenDialog({ title, onClose, children, actions, size = "sm", alert = false, dirty = false }: DialogProps) {
  const titleId = useId();
  const depth = useContext(DialogDepth);
  const layer = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const pressedOnBackdrop = useRef(false);

  useLayoutEffect(() => {
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const root = layerRoot();
    if (dialogs.length === 0) {
      background = [...document.body.children].filter(
        (el): el is HTMLElement => el instanceof HTMLElement && el !== root && !el.hasAttribute("inert"),
      );
      for (const el of background) el.setAttribute("inert", "");
    }
    const entry = { layer: layer.current!, opener, depth };
    dialogs.push(entry);
    // Child effects can run before their parent on the initial mount.
    dialogs.sort((a, b) => a.depth - b.depth);
    updateLayers();

    // The safest button, when the dialog marks one with `data-autofocus`;
    // else the first control of the body, else of the box.
    const safest = box.current?.querySelector<HTMLElement>("[data-autofocus]") ?? null;
    const first =
      safest ?? (body.current && focusableIn(body.current)[0]) ?? (box.current && focusableIn(box.current)[0]);
    if (dialogs.at(-1) === entry) (first ?? box.current)?.focus();

    return () => {
      const wasTop = dialogs.at(-1) === entry;
      dialogs.splice(dialogs.indexOf(entry), 1);
      updateLayers();
      if (dialogs.length === 0) {
        for (const el of background) el.removeAttribute("inert");
        background = [];
      }
      if (wasTop && opener?.isConnected && !opener.closest("[inert]")) opener.focus();
    };
  }, [depth]);

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (dialogs.at(-1)?.layer !== layer.current) return;
    if (e.key === "Escape") {
      e.stopPropagation();
      onClose();
      return;
    }
    if (e.key !== "Tab" || box.current === null) return;
    const items = focusableIn(box.current);
    const first = items[0];
    const last = items[items.length - 1];
    if (first === undefined || last === undefined) return;
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  };

  return (
    <DialogDepth.Provider value={depth + 1}>
      <div ref={layer} className="ow-dialog-layer">
        <div
          className="ow-dialog-backdrop"
          onPointerDown={(e) => {
            pressedOnBackdrop.current = e.target === e.currentTarget;
          }}
          onClick={(e) => {
            const onBackdrop = e.target === e.currentTarget && pressedOnBackdrop.current;
            pressedOnBackdrop.current = false;
            if (!onBackdrop || dialogs.at(-1)?.layer !== layer.current) return;
            // With unsaved input it stays open, and keeps focus for Escape.
            if (dirty) box.current?.focus();
            else onClose();
          }}
        />
        <div
          ref={box}
          role={alert ? "alertdialog" : "dialog"}
          aria-modal="true"
          aria-labelledby={titleId}
          tabIndex={-1}
          className={`ow-dialog ow-dialog--${size}`}
          onKeyDown={onKeyDown}
        >
          <header className="ow-dialog__header">
            <h2 id={titleId} className="ow-dialog__title">
              {title}
            </h2>
            <IconButton icon="x" label={controlsText.close} onClick={onClose} />
          </header>
          <div ref={body} className="ow-dialog__body">
            {children}
          </div>
          {actions !== undefined && <footer className="ow-dialog__actions">{actions}</footer>}
        </div>
      </div>
    </DialogDepth.Provider>
  );
}
