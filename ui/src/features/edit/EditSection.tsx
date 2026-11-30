// A named section of the edit panel that folds under its header, like the
// details panel's (docs/06-editing-and-file-actions.md, "Toolbar"; owner's
// feedback on 0.2.3, issue 278). Whether each is open is kept in the
// `sections` setting under `edit.<id>`.

import { useId, useState, type CSSProperties, type ReactNode } from "react";
import { Icon } from "../../icons";
import { useSettingsStore } from "../app/settings";

/** The edit panel's sections, in the order the panel shows them. */
export type EditSectionId = "presets" | "crop" | "light" | "levels_curve" | "colour";

/** The `sections` setting's key for an edit section. */
export const editSectionKey = (id: EditSectionId) => `edit.${id}`;

/** Open when the setting has no entry: all but Levels and curve. */
const OPEN_BY_DEFAULT: Record<EditSectionId, boolean> = {
  presets: true,
  crop: true,
  light: true,
  levels_curve: false,
  colour: true,
};

/** A section's open state, kept in the `sections` setting. */
export function useSectionOpen(id: EditSectionId): [boolean, () => void] {
  const key = editSectionKey(id);
  const stored = useSettingsStore((s) => s.settings?.sections);
  const update = useSettingsStore((s) => s.update);
  const [local, setLocal] = useState<boolean | null>(null);
  const open = local ?? stored?.[key] ?? OPEN_BY_DEFAULT[id];
  const toggle = () => {
    setLocal(!open);
    // The newest map, so two sections toggled quickly both stay as set.
    const now = useSettingsStore.getState().settings?.sections ?? stored;
    void update({ sections: { ...now, [key]: !open } });
  };
  return [open, toggle];
}

/**
 * The header (a chevron and the name, with `aria-expanded`) and, while
 * open, the body. A folded section's body is not mounted.
 */
export function EditSection({
  id,
  title,
  className,
  style,
  children,
}: {
  id: EditSectionId;
  title: string;
  className?: string;
  style?: CSSProperties;
  children: ReactNode;
}) {
  const [open, toggle] = useSectionOpen(id);
  const bodyId = useId();
  const classes = ["ow-edit__section", `ow-edit__section--${id}`];
  if (!open) classes.push("ow-edit__section--folded");
  if (className !== undefined) classes.push(className);
  return (
    <section className={classes.join(" ")} data-section={id} style={style}>
      <h3 className="ow-edit__heading">
        <button type="button" className="ow-edit__toggle" aria-expanded={open} aria-controls={open ? bodyId : undefined} onClick={toggle}>
          <Icon name={open ? "chevron-down" : "chevron-right"} size="sm" />
          {title}
        </button>
      </h3>
      {open && (
        <div id={bodyId} className="ow-edit__section-body">
          {children}
        </div>
      )}
    </section>
  );
}
