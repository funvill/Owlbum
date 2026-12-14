import { useCallback, useEffect } from "react";
import { AboutDialog } from "../app/AboutDialog";
import { closeAbout, useAboutOpen } from "../app/aboutOpen";
import { FatalDialog, UpdateMessageDialog, UpdateNotice, WhatsNewDialog } from "../app/LifecycleDialogs";
import { useRegionKeys } from "../app/regions";
import { useShortcutKey, type Where } from "../app/shortcuts";
import { SettingsDialog } from "../app/SettingsDialog";
import { closeSettings, useSettingsOpen } from "../app/settingsOpen";
import { ShortcutOverlay } from "../app/ShortcutOverlay";
import { useEditStore } from "../edit/mode";
import { useGridStore } from "../grid";
import { useFullScreenEsc } from "../viewer/fullScreen";
import { useSlideshowStore } from "../viewer/slideshowState";
import { useViewerStore } from "../viewer/store";
import { FilterBar } from "../organise";
import { AlbumBanners } from "./AlbumBanners";
import { Body, bodyState } from "./Body";
import { Notices } from "./Notices";
import { OpenQuestions } from "./OpenQuestions";
import { ReadingBar } from "./ReadingBar";
import { useAlbumStore } from "./session";
import { useAppKeys } from "./MoreMenu";
import { TaggingBar } from "./TaggingBar";
import { TaggingHint } from "./TaggingHint";
import { CopiesBar } from "../files/SaveCopies";
import { TopBar } from "./TopBar";
import "./Shell.css";

/**
 * The whole window, top to bottom (docs/04-browsing.md, "Whole window"):
 * the top bar, the album banners, the reading bar (in the filter bar
 * while that shows), the tagging bar (or,
 * until there is a tagger, the line that says tagging exists), the notices, the filter bar (while an album with photos is open) and the body,
 * with the questions opening asks over them.
 */
export function Shell() {
  const review = useAlbumStore((s) => bodyState(s) === "review");
  const editing = useEditStore((s) => s.photoId !== null);
  const viewing = useViewerStore((s) => s.open);
  const view = useGridStore((s) => s.query.view);
  const settingsOpen = useSettingsOpen((s) => s.open);
  const aboutOpen = useAboutOpen((s) => s.open);
  const showing = useSlideshowStore((s) => s.open);
  const here: Where = editing ? "edit" : showing ? "slideshow" : viewing ? "viewer" : "browse";
  const where = useCallback(
    (): Where =>
      useEditStore.getState().photoId !== null
        ? "edit"
        : useSlideshowStore.getState().open
          ? "slideshow"
          : useViewerStore.getState().open
            ? "viewer"
            : "browse",
    [],
  );
  const browsing = useCallback(() => where() === "browse", [where]);
  // `?` opens the shortcut overlay from every place (docs/08, "The overlay").
  useShortcutKey(where);
  // The old menu bar's keys: the page handles them now (issue 197).
  useAppKeys(where);
  // Esc leaves full screen at once (issue 225).
  useFullScreenEsc(browsing);
  // F6 and Shift+F6 move between the regions (docs/09, "Accessibility baseline").
  useRegionKeys();
  useEffect(() => {
    void useAlbumStore.getState().start();
  }, []);

  return (
    <div className="ow-shell">
      <TopBar />
      <UpdateNotice />
      <AlbumBanners />
      {!review && <ReadingBar />}
      <TaggingBar />
      <TaggingHint />
      <CopiesBar />
      <Notices />
      {review && <FilterBar end={<ReadingBar inRow />} />}
      <main className="ow-shell__body">
        <Body />
      </main>
      <OpenQuestions />
      <ShortcutOverlay here={here} view={view} />
      <SettingsDialog open={settingsOpen} onClose={closeSettings} />
      <AboutDialog open={aboutOpen} onClose={closeAbout} />
      <WhatsNewDialog />
      <UpdateMessageDialog />
      <FatalDialog />
    </div>
  );
}
