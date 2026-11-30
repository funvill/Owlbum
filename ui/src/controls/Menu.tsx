import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import { Icon, type IconName } from "../icons";
import { IconButton } from "./Button";
import { layerRoot } from "./layers";
import { placeWithin, viewSize, type Point, type Size } from "./place";
import { Tooltip } from "./Tooltip";
import "./Menu.css";

export { placeWithin } from "./place";

export interface MenuItem {
  id: string;
  label: string;
  icon?: IconName;
  /** Shown in the muted colour at the right, such as "Ctrl+C". */
  shortcut?: string;
  /** For a row that toggles: whether it is on. */
  checked?: boolean;
  /** Deletes: drawn with the error colour. */
  danger?: boolean;
  /** Why the row cannot be used now; it is then disabled. */
  disabledReason?: string;
  /** A tooltip for the row while it is enabled. */
  tooltip?: string;
  /** What choosing it does. A row with a submenu opens that instead. */
  onSelect?: () => void;
  /** The rows of a menu that opens beside this row: on hover, a click, Right, Enter or Space. */
  submenu?: MenuEntry[];
}

/** A row, or a rule between groups of rows. */
export type MenuEntry = MenuItem | "separator";

interface MenuProps {
  /** The name of the menu, usually the label of what opened it. */
  label: string;
  /** Where it opens: where the click was, or under the button. */
  at: Point;
  entries: MenuEntry[];
  onClose: () => void;
  /** Gets focus back when the menu closes with Escape or a choice. */
  returnFocus?: HTMLElement | null;
  /** A click here does not count as a click outside (the button that opened it). */
  anchor?: HTMLElement | null;
}

interface SubmenuProps {
  /** The row that opened it: it opens beside it, and Left or Escape gives it focus back. */
  parentRow: HTMLElement;
  /** Closes the whole menu: after a choice, Tab or a press outside every menu of the tree. */
  onDone: () => void;
  /** Opened by hovering: its first row does not take focus. */
  quiet: boolean;
  /** The id every menu of the tree carries, so a press in any of them is not outside. */
  tree: string;
}

/** Where a submenu goes: beside its row, on the left when the right has no room. */
export function besideRow(row: DOMRect, size: Size, view: Size): Point {
  const x = row.right + size.width <= view.width ? row.right : row.left - size.width;
  return placeWithin({ x, y: row.top }, size, view);
}

/**
 * A menu in the layer root: rows with an icon, a label and a shortcut,
 * moved through with the arrow keys, Home and End, chosen with Enter, Space
 * or a click, closed with Escape, Tab or a click outside. It opens where it
 * is asked to and moves to stay inside the window. A row with a submenu
 * shows a chevron and opens it beside itself; Left or Escape goes back.
 * docs/09-visual-design.md, "Menus".
 */
export function Menu(props: MenuProps) {
  return <MenuLayer {...props} />;
}

function MenuLayer({
  label,
  at,
  entries,
  onClose,
  returnFocus,
  anchor,
  sub: asSub,
}: MenuProps & { sub?: SubmenuProps }) {
  const id = useId();
  const tree = asSub?.tree ?? id;
  const ref = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<Point>(at);
  /** The submenu open beside this menu; `focus` when a key or click opened it. */
  const [open, setOpen] = useState<{ id: string; row: HTMLElement; focus: boolean } | null>(null);
  const items = entries.filter((e): e is MenuItem => e !== "separator");
  const reasonId = (item: MenuItem) => `${id}-${item.id}-reason`;

  const rows = () => [...(ref.current?.querySelectorAll<HTMLElement>("[data-menu-row]") ?? [])];

  /** Closes the whole menu; a submenu hands this to the menu that opened it. */
  const close = (refocus: boolean) => {
    if (asSub !== undefined) {
      asSub.onDone();
      return;
    }
    onClose();
    if (refocus) returnFocus?.focus();
  };
  /** Closes only this submenu and gives its row focus back. */
  const back = () => {
    onClose();
    asSub?.parentRow.focus();
  };

  const parentRow = asSub?.parentRow;
  const quiet = asSub?.quiet ?? false;
  useLayoutEffect(() => {
    const menu = ref.current;
    if (menu === null) return;
    const size = { width: menu.offsetWidth, height: menu.offsetHeight };
    setPlace(
      parentRow === undefined
        ? placeWithin(at, size, viewSize())
        : besideRow(parentRow.getBoundingClientRect(), size, viewSize()),
    );
    if (!quiet) rows()[0]?.focus();
  }, [at, parentRow, quiet]);

  // A press anywhere outside the menu and its submenus closes it. Only the
  // first menu listens: a submenu closes when another row is hovered.
  const isSub = asSub !== undefined;
  useEffect(() => {
    if (isSub) return;
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node;
      if (ref.current?.contains(target) || anchor?.contains(target)) return;
      if (target instanceof Element && target.closest(`[data-menu-tree="${tree}"]`) !== null) return;
      onClose();
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    return () => document.removeEventListener("pointerdown", onPointerDown, true);
  }, [onClose, anchor, tree, isSub]);

  const openSub = (item: MenuItem, row: HTMLElement, focus: boolean) => {
    if (open !== null && open.id === item.id && (open.focus || !focus)) return;
    setOpen({ id: item.id, row, focus });
  };

  const choose = (item: MenuItem, row: HTMLElement | undefined) => {
    if (item.disabledReason !== undefined) return;
    if (item.submenu !== undefined) {
      if (row !== undefined) openSub(item, row, true);
      return;
    }
    close(true);
    item.onSelect?.();
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    // A submenu is a child in the React tree, so its keys arrive here too.
    if (!(e.target instanceof Node) || !(ref.current?.contains(e.target) ?? false)) return;
    const all = rows();
    const now = all.indexOf(document.activeElement as HTMLElement);
    const go = (i: number) => all[(i + all.length) % all.length]?.focus();
    const row = all[now];
    const item = items.find((i) => i.id === row?.dataset.menuRow);
    switch (e.key) {
      case "ArrowDown":
        go(now + 1);
        break;
      case "ArrowUp":
        go(now - 1);
        break;
      case "Home":
        go(0);
        break;
      case "End":
        go(all.length - 1);
        break;
      case "ArrowRight":
        if (item?.submenu === undefined) return;
        choose(item, row);
        break;
      case "ArrowLeft":
        if (asSub === undefined) return;
        back();
        break;
      case "Escape":
        e.stopPropagation();
        if (asSub !== undefined) back();
        else close(true);
        break;
      case "Tab":
        close(true);
        break;
      case "Enter":
      case " ":
        if (item !== undefined) choose(item, row);
        break;
      default:
        return;
    }
    e.preventDefault();
  };

  const openItem = open === null ? undefined : items.find((i) => i.id === open.id);

  return createPortal(
    <>
      <div
        ref={ref}
        role="menu"
        aria-label={label}
        className="ow-menu"
        data-menu-tree={tree}
        style={{ left: place.x, top: place.y }}
        onKeyDown={onKeyDown}
      >
        {entries.map((entry, i) => {
          if (entry === "separator") return <div key={`separator-${i}`} role="separator" className="ow-menu__rule" />;
          const disabled = entry.disabledReason !== undefined;
          const toggles = entry.checked !== undefined;
          const opens = entry.submenu !== undefined;
          const row = (
            <div
              key={entry.id}
              data-menu-row={entry.id}
              role={toggles ? "menuitemcheckbox" : "menuitem"}
              aria-checked={toggles ? entry.checked : undefined}
              aria-disabled={disabled || undefined}
              aria-describedby={disabled ? reasonId(entry) : undefined}
              aria-keyshortcuts={entry.shortcut}
              aria-haspopup={opens ? "menu" : undefined}
              aria-expanded={opens ? open?.id === entry.id : undefined}
              tabIndex={-1}
              className={["ow-menu__row", entry.danger === true && "ow-menu__row--danger"].filter(Boolean).join(" ")}
              onClick={(e) => choose(entry, e.currentTarget)}
              onPointerMove={(e) => {
                const el = e.currentTarget;
                if (document.activeElement !== el) el.focus();
                if (opens && !disabled) openSub(entry, el, false);
                else if (open !== null) setOpen(null);
              }}
            >
              <span className="ow-menu__icon">
                {toggles ? entry.checked && <Icon name="check" /> : entry.icon && <Icon name={entry.icon} />}
              </span>
              <span className="ow-menu__label">{entry.label}</span>
              {entry.shortcut !== undefined && (
                <span className="ow-menu__shortcut" aria-hidden="true">
                  {entry.shortcut}
                </span>
              )}
              {opens && (
                <span className="ow-menu__more" aria-hidden="true">
                  <Icon name="chevron-right" />
                </span>
              )}
            </div>
          );
          const tip = disabled ? entry.disabledReason : entry.tooltip;
          return tip !== undefined ? (
            <Tooltip key={entry.id} text={tip} describe={false}>
              {row}
            </Tooltip>
          ) : (
            row
          );
        })}
      </div>
      <div className="ow-visually-hidden">
        {items
          .filter((item) => item.disabledReason !== undefined)
          .map((item) => (
            <span key={item.id} id={reasonId(item)}>
              {item.disabledReason}
            </span>
          ))}
      </div>
      {open !== null && openItem?.submenu !== undefined && (
        <MenuLayer
          key={open.id}
          label={openItem.label}
          at={at}
          entries={openItem.submenu}
          onClose={() => setOpen(null)}
          sub={{ parentRow: open.row, onDone: () => close(true), quiet: !open.focus, tree }}
        />
      )}
    </>,
    layerRoot(),
  );
}

interface MenuButtonProps {
  label: string;
  icon: IconName;
  entries: MenuEntry[];
  shortcut?: string;
}

/** An icon button that opens a menu under itself. */
export function MenuButton({ label, icon, entries, shortcut }: MenuButtonProps) {
  const [open, setOpen] = useState<{ at: Point; button: HTMLElement } | null>(null);
  return (
    <>
      <IconButton
        icon={icon}
        label={label}
        shortcut={shortcut}
        aria-haspopup="menu"
        aria-expanded={open !== null}
        onClick={(e) => {
          if (open !== null) {
            setOpen(null);
            return;
          }
          const button = e.currentTarget;
          const rect = button.getBoundingClientRect();
          setOpen({ at: { x: rect.left, y: rect.bottom }, button });
        }}
      />
      {open !== null && (
        <Menu
          label={label}
          at={open.at}
          entries={entries}
          returnFocus={open.button}
          anchor={open.button}
          onClose={() => setOpen(null)}
        />
      )}
    </>
  );
}
