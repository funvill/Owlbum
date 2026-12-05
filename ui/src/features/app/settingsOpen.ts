// Whether the Settings dialog is open, and which of its tabs shows. The top
// bar's gear and the shortcut overlay's Settings button both open it
// (docs/08-desktop-and-release.md, "Settings dialog").

import { create } from "zustand";

/** The Settings dialog's tabs, in order (owner's feedback on 0.2.2, issue 268). */
export const SETTINGS_TABS = ["general", "editing", "appearance", "maps", "fields", "tagging", "updates"] as const;

/** A tab of the Settings dialog. */
export type SettingsSection = (typeof SETTINGS_TABS)[number];

/**
 * `section` is the tab shown. It outlives closing the dialog, so Settings
 * opens again at the tab last used (for this run of Owlbum); null is General.
 */
export const useSettingsOpen = create<{ open: boolean; section: SettingsSection | null }>(() => ({
  open: false,
  section: null,
}));

/** Opens Settings at `section` when one is given (the tagging notes' Settings link), else at the last tab. */
export function openSettings(section: SettingsSection | null = null): void {
  useSettingsOpen.setState((s) => ({ open: true, section: section ?? s.section }));
}

/** Shows another tab of the open dialog. */
export function showSettingsTab(section: SettingsSection): void {
  useSettingsOpen.setState({ section });
}

export function closeSettings(): void {
  useSettingsOpen.setState({ open: false });
}
