import { useEffect, useState } from "react";
import { api } from "../../api";
import { Banner, Button } from "../../controls";
import { taggingHintText as t } from "../../text/album";
import { useSettingsStore } from "../app/settings";
import { openSettings, useSettingsOpen } from "../app/settingsOpen";
import { useAlbumStore } from "./session";

const seen = () => useSettingsStore.getState().update({ "tagging.notice_seen": true });

/**
 * One line above the first album opened, saying that Owlbum can tag photos
 * and leading to Settings → Photo tagging (docs/07-tagging.md, "The
 * first-album line"; issue 329). It downloads nothing. Closing it or
 * following it means it never shows again; someone who has a tagger never
 * sees it.
 */
export function TaggingHint() {
  const folder = useAlbumStore((s) => (s.status !== null && s.status.view_only === null && s.status.photos > 0 ? s.status.folder : null));
  const wanted = useSettingsStore((s) => s.settings !== null && !s.settings["tagging.notice_seen"]);
  const inSettings = useSettingsOpen((s) => s.open);
  const [taggers, setTaggers] = useState<number | null>(null);
  const asks = wanted && folder !== null && !inSettings;
  // Read again when Settings closes: a tagger may have been added there.
  useEffect(() => {
    if (!asks) return;
    let gone = false;
    api()
      .invoke("tagging_taggers")
      .then((list) => {
        if (!gone) setTaggers(list.taggers.length);
      })
      .catch(() => {
        // Without the list the line stays away.
      });
    return () => {
      gone = true;
    };
  }, [asks]);
  if (!wanted || folder === null || taggers !== 0) return null;
  return (
    <Banner
      tone="info"
      icon="info"
      onDismiss={() => void seen()}
      dismissLabel={t.dismiss}
      actions={
        <Button
          size="sm"
          onClick={() => {
            // Settings reads every setting as it opens, so this one is saved first.
            void seen().then(() => openSettings("tagging"));
          }}
        >
          {t.open}
        </Button>
      }
    >
      {t.text}
    </Banner>
  );
}
