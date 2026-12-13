import { useState } from "react";
import type { TaggerTags } from "../../api/bindings/TaggerTags";
import { Button } from "../../controls";
import { taggingSettingsText as t } from "../../text/app";
import { taggerSectionText } from "../../text/details";
import { useAlbumStore, viewOnlyReason } from "../album";
import { busyKey, regenerate, useRegenerateStore } from "../details/regenerate";
import { useGridStore } from "../grid/store";

interface Props {
  tagger: string;
  name: string;
  unavailable: string | null;
}

/** A real run on the selected photo, without starting the album queue. */
export function ModelTest({ tagger, name, unavailable }: Props) {
  const current = useGridStore((s) => s.current);
  const album = useAlbumStore((s) => s.status);
  const busy = useRegenerateStore((s) => current !== null && s.busy.includes(busyKey(current.id, tagger)));
  const [reply, setReply] = useState<{ photo: number; root: string; tags: TaggerTags | null } | null>(null);
  const reason = album === null || current === null ? t.program.noPhoto : viewOnlyReason(album) ?? unavailable;
  const shown = reply !== null && reply.photo === current?.id && reply.root === album?.root ? reply : null;
  const result = shown?.tags ?? null;

  const run = async () => {
    if (reason !== null || current === null || album === null) return;
    const id = current.id;
    setReply(null);
    const tags = await regenerate(id, 0, tagger, true);
    const result = tags?.taggers.find((s) => s.id === tagger);
    if (tags !== null && useGridStore.getState().current?.id === id && useAlbumStore.getState().status?.root === album.root) {
      setReply({ photo: id, root: album.root, tags: result ?? null });
    }
  };

  return (
    <div className="ow-tagging-settings__test">
      <div>
        <Button size="sm" aria-label={t.program.testLabel(name)} busy={busy}
          {...(reason === null ? {} : { disabledReason: reason })} onClick={() => void run()}>
          {busy ? t.program.testing : t.program.test}
        </Button>
      </div>
      <p className="ow-settings__note">{t.modelTest.effect}</p>
      <div role="status">
        {shown !== null && <>
          <p className="ow-settings__note">{t.modelTest.saved}</p>
          {result === null && <p>{t.modelTest.empty}</p>}
          {result?.description != null && <p>{result.description}</p>}
          {result !== null && result.labels.length + result.objects.length > 0 && <p>{[
            ...result.labels, ...result.objects.map((o) => taggerSectionText.count(o.label, o.count)),
          ].join(", ")}</p>}
        </>}
      </div>
    </div>
  );
}
