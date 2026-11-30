import { useId, useRef, type KeyboardEvent, type ReactNode } from "react";
import "./Tabs.css";

export interface TabOption {
  value: string;
  label: string;
}

interface TabsProps {
  /** The tab list's accessible name. */
  label: string;
  tabs: TabOption[];
  value: string;
  onChange: (value: string) => void;
  /** The chosen tab's panel. */
  children: ReactNode;
}

/**
 * Tabs in a list on the left with the chosen tab's panel beside it; in a
 * narrow window the list becomes a row above the panel. The WAI-ARIA tabs
 * pattern: the list is one Tab stop (roving tabindex); the arrow keys move
 * and choose, Home and End go to the first and the last.
 * docs/09-visual-design.md, "Tabs".
 */
export function Tabs({ label, tabs, value, onChange, children }: TabsProps) {
  const base = useId();
  const buttons = useRef<Map<string, HTMLButtonElement>>(new Map());
  const tabId = (v: string) => `${base}-tab-${v}`;
  const panelId = `${base}-panel`;
  const chosen = tabs.some((t) => t.value === value) ? value : tabs[0]?.value;

  const choose = (next: TabOption | undefined) => {
    if (next === undefined) return;
    onChange(next.value);
    buttons.current.get(next.value)?.focus();
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const at = tabs.findIndex((t) => t.value === chosen);
    const step = (by: number) => tabs[(at + by + tabs.length) % tabs.length];
    const moves: Record<string, () => TabOption | undefined> = {
      ArrowDown: () => step(1),
      ArrowRight: () => step(1),
      ArrowUp: () => step(-1),
      ArrowLeft: () => step(-1),
      Home: () => tabs[0],
      End: () => tabs[tabs.length - 1],
    };
    const move = moves[e.key];
    if (move === undefined) return;
    e.preventDefault();
    choose(move());
  };

  return (
    <div className="ow-tabs">
      <div role="tablist" aria-label={label} aria-orientation="vertical" className="ow-tabs__list" onKeyDown={onKeyDown}>
        {tabs.map((tab) => {
          const on = tab.value === chosen;
          return (
            <button
              key={tab.value}
              ref={(el) => {
                if (el === null) buttons.current.delete(tab.value);
                else buttons.current.set(tab.value, el);
              }}
              id={tabId(tab.value)}
              type="button"
              role="tab"
              aria-selected={on}
              aria-controls={on ? panelId : undefined}
              tabIndex={on ? 0 : -1}
              className="ow-tabs__tab"
              onClick={() => choose(tab)}
            >
              {tab.label}
            </button>
          );
        })}
      </div>
      {chosen !== undefined && (
        <div
          key={chosen}
          id={panelId}
          role="tabpanel"
          aria-labelledby={tabId(chosen)}
          className="ow-tabs__panel"
        >
          {children}
        </div>
      )}
    </div>
  );
}
