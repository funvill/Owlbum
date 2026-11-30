import { useEffect, useState } from "react";
import { api } from "../../api";
import type { PhotoDetail } from "../../api/bindings/PhotoDetail";
import { flushSync } from "react-dom";
import { Menu, type MenuEntry } from "../../controls";
import type { Point } from "../../controls/place";
import { matchKey, primaryKey } from "../../keys";
import { filesText } from "../../text/files";
import { useAlbumStore, viewOnlyReason } from "../album";
import { BLOCK, copyOnlyLabel, gridBlocks, useGridStore } from "../grid";
import { turn } from "../edit/turn";
import { isEditing, notEditable, openEdit } from "../edit/mode";
import { applyPreset, usePresets } from "../edit/presets";
import { askSaveAll } from "../edit/SaveAllButton";
import { beingSaved, refreshEditStatus, revertToOriginal, savable as savableCount, saveToFile, saving, useSaveStore } from "../edit/save";
import { useSettingsStore } from "../app/settings";
import { useViewerStore } from "../viewer/store";
import { editText } from "../../text/edit";
import { copiesText } from "../../text/copies";
import { setFilter, toggleFlag } from "../organise";
import { bin, copyPaths, copyPhotos, revealPhoto, trashPhotos } from "./actions";
import { openSaveCopies, useCopiesStore } from "./SaveCopies";
import { filterEntries } from "./filterMenu";
import { selectedTargets } from "./targets";

const t = filesText.menu;

/** The row of photo `id` among the rows the grid holds. */
function rowOf(id: number) {
  const blocks = gridBlocks();
  for (const b of blocks.held()) {
    for (let i = b * BLOCK; i < (b + 1) * BLOCK; i++) {
      const row = blocks.row(i);
      if (row?.id === id) return row;
    }
  }
  return undefined;
}

/** A scroll this long after the menu opened closes it (one that opening caused does not). */
const SCROLL_GRACE_MS = 200;

export interface PhotoMenuProps {
  /** Where the right-click was. */
  at: Point;
  /** The photo right-clicked; already in the selection. */
  photoId: number;
  onClose: () => void;
}

/**
 * The photo menu (docs/06-editing-and-file-actions.md, "The photo menu"):
 * edit, rotate and flip, apply preset, the save items, copy, copy path, show in folder,
 * star, hide and move to the bin.
 */
export function PhotoMenu({ at, photoId, onClose }: PhotoMenuProps) {
  const status = useAlbumStore((s) => s.status);
  const viewOnly = status === null ? null : viewOnlyReason(status);
  const targets = selectedTargets();
  const all = targets.includes(photoId) ? targets : [photoId];
  const current = useGridStore.getState().current;
  const row = current === null ? undefined : gridBlocks().row(current.index);
  const starred = row?.star ?? false;
  const hidden = row?.hidden ?? false;
  const blocked = viewOnly ?? undefined;
  // Rotate and flip need a target that can be edited; the reason comes
  // from the first that cannot (docs/06-editing-and-file-actions.md, "Formats").
  const why = (id: number): string | null => {
    const r = rowOf(id);
    return r === undefined ? null : notEditable(r);
  };
  const reasons = all.map(why);
  const turnBlocked = blocked ?? (reasons.every((r) => r !== null) ? (reasons[0] ?? undefined) : undefined);

  // The save items (docs/06, "The photo menu"): Save and Save all only in
  // `file` mode; all four hidden while edit mode is open.
  const fileMode = useSettingsStore((s) => s.settings?.edit_target === "file");
  const editStatus = useSaveStore((s) => s.status);
  const busy = useSaveStore((s) => s.running) || saving();
  const edited = all.filter((id) => rowOf(id)?.edit_plan != null);
  const copyOnly = edited.map((id) => copyOnlyLabel(rowOf(id)?.file_name ?? ""));
  const savable = edited.filter((_, i) => copyOnly[i] === null);
  const busyReason = busy ? editText.saving : undefined;
  const copiesBusy = useCopiesStore((s) => s.running !== null);
  const ownRow = rowOf(photoId);
  const editSaving = useSaveStore((st) => (ownRow === undefined ? null : beingSaved(ownRow, st)));
  const saveBlocked =
    blocked ?? busyReason ?? (savable.length === 0 && copyOnly[0] != null ? editText.copyOnly(copyOnly[0]) : undefined);
  useEffect(() => {
    void refreshEditStatus();
  }, []);

  // The Filter submenu is made from the photo's details (issue 251).
  const [detail, setDetail] = useState<PhotoDetail | null>(null);
  useEffect(() => {
    let live = true;
    api()
      .invoke("photo_detail", { id: photoId })
      .then(
        (d) => {
          if (live) setDetail(d);
        },
        () => {},
      );
    return () => {
      live = false;
    };
  }, [photoId]);
  // Apply preset (issue 255): built-in presets, then the owner's.
  const presets = usePresets();
  const presetRows = (own: boolean): MenuEntry[] =>
    (presets ?? [])
      .filter((p) => p.own === own)
      .map((p) => ({ id: p.key, label: p.name, onSelect: () => void applyPreset(all, p.look) }));
  const ownRows = presetRows(true);
  const presetEntry: MenuEntry = {
    id: "apply-preset",
    label: editText.presets.menu,
    icon: "sliders",
    tooltip: editText.presets.menuTooltip,
    disabledReason: turnBlocked ?? (presets === null ? editText.presets.menuLoading : undefined),
    submenu: [...presetRows(false), ...(ownRows.length > 0 ? (["separator", ...ownRows] as MenuEntry[]) : [])],
  };
  const filter = useGridStore((s) => s.query.filter);
  const formats = useGridStore((s) => s.facets?.formats);
  const formatLabel = (id: string) => formats?.find((f) => f.format === id)?.label ?? id.toUpperCase();
  const filterEntry: MenuEntry = {
    id: "filter",
    label: t.filter.label,
    icon: "filter",
    tooltip: t.filter.tooltip,
    disabledReason: detail === null ? t.filter.loading : undefined,
    submenu: detail === null ? [] : filterEntries(detail, filter, setFilter, formatLabel),
  };
  const saveEntries: MenuEntry[] = isEditing()
    ? []
    : [
        ...(fileMode && edited.length > 0
          ? [
              {
                id: "save",
                label: editText.save(savable.length),
                icon: "check" as const,
                tooltip: editText.saveTooltip(bin()),
                disabledReason: saveBlocked,
                onSelect: () => void saveToFile(savable),
              },
            ]
          : []),
        // Save as… saves copies of every target into a folder (issue 238).
        {
          id: "save-as",
          label: copiesText.menuItem,
          icon: "download" as const,
          tooltip: copiesText.menuTooltip,
          disabledReason: copiesBusy ? copiesText.barRegion : undefined,
          onSelect: () => openSaveCopies(all, ownRow?.file_name ?? ""),
        },
        ...(fileMode && savableCount(editStatus) > 0
          ? [
              {
                id: "save-all",
                label: editText.saveAll(savableCount(editStatus)),
                icon: "check" as const,
                tooltip: editText.saveAllTooltip,
                disabledReason: blocked ?? busyReason,
                onSelect: askSaveAll,
              },
            ]
          : []),
        ...(edited.length > 0
          ? [
              {
                id: "revert",
                label: editText.revert,
                icon: "undo" as const,
                tooltip: editText.revertTooltip,
                disabledReason: blocked ?? busyReason,
                onSelect: () => void revertToOriginal(edited),
              },
            ]
          : []),
      ];

  // The window losing focus or changing size, or a later scroll, closes it.
  useEffect(() => {
    const opened = performance.now();
    const onScroll = () => {
      if (performance.now() - opened > SCROLL_GRACE_MS) onClose();
    };
    window.addEventListener("blur", onClose);
    window.addEventListener("resize", onClose);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("wheel", onScroll, true);
    return () => {
      window.removeEventListener("blur", onClose);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("wheel", onScroll, true);
    };
  }, [onClose]);

  // A review key closes the menu and then acts as usual (docs/06, "The
  // photo menu"): the menu's own keys (arrows, Home, End, Enter, Space,
  // Esc, Tab) stay its own. The key is handed back to what had focus
  // before the menu took it, so the listeners that skip keys inside a
  // menu see it.
  const [opener] = useState(() => document.activeElement);
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target instanceof Element ? e.target : null;
      if (target?.closest('[role="menu"]') == null) return;
      const place = useViewerStore.getState().open ? "viewer" : "browse";
      if (matchKey(e, { place, focus: "menu" }) === null) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      flushSync(onClose);
      const back = opener instanceof HTMLElement && opener.isConnected ? opener : document.body;
      back.focus();
      const { key, code, ctrlKey, shiftKey, altKey, metaKey, repeat } = e;
      back.dispatchEvent(
        new KeyboardEvent("keydown", { key, code, ctrlKey, shiftKey, altKey, metaKey, repeat, bubbles: true, cancelable: true }),
      );
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [onClose, opener]);

  const entries: MenuEntry[] = [
    {
      id: "edit",
      label: t.edit,
      icon: "crop",
      shortcut: primaryKey("browse.edit"),
      disabledReason: blocked ?? why(photoId) ?? editSaving ?? undefined,
      onSelect: () => void openEdit(photoId),
    },
    {
      id: "rotate-left",
      label: t.rotateLeft,
      icon: "rotate-ccw",
      shortcut: primaryKey("browse.rotate_left"),
      disabledReason: turnBlocked,
      onSelect: () => void turn("rotate_left", "selection", all),
    },
    {
      id: "rotate-right",
      label: t.rotateRight,
      icon: "rotate-cw",
      shortcut: primaryKey("browse.rotate_right"),
      disabledReason: turnBlocked,
      onSelect: () => void turn("rotate_right", "selection", all),
    },
    {
      id: "flip",
      label: t.flip,
      icon: "flip-h",
      disabledReason: turnBlocked,
      onSelect: () => void turn("flip", "selection", all),
    },
    presetEntry,
    ...(saveEntries.length > 0 ? (["separator", ...saveEntries] as MenuEntry[]) : []),
    "separator",
    {
      id: "copy",
      label: t.copy(all.length),
      icon: "image",
      shortcut: primaryKey("browse.copy"),
      onSelect: () => void copyPhotos(all),
    },
    {
      id: "copy-path",
      label: t.copyPath(all.length),
      icon: "copy",
      onSelect: () => void copyPaths(all),
    },
    {
      id: "reveal",
      label: t.reveal,
      icon: "folder",
      onSelect: () => void revealPhoto(photoId),
    },
    "separator",
    filterEntry,
    "separator",
    {
      id: "star",
      label: starred ? t.unstar : t.star,
      icon: "star",
      shortcut: primaryKey("browse.star"),
      disabledReason: blocked,
      onSelect: () => void toggleFlag("star", "selection"),
    },
    {
      id: "hide",
      label: hidden ? t.unhide : t.hide,
      icon: "eye-off",
      shortcut: primaryKey("browse.hide"),
      disabledReason: blocked,
      onSelect: () => void toggleFlag("hidden", "selection"),
    },
    "separator",
    {
      id: "trash",
      label: t.trash(bin()),
      icon: "trash",
      shortcut: primaryKey("browse.trash") === "Delete" ? "Del" : primaryKey("browse.trash"),
      danger: true,
      disabledReason: blocked,
      onSelect: () => void trashPhotos(all),
    },
  ];

  return <Menu label={t.label} at={at} entries={entries} onClose={onClose} />;
}
