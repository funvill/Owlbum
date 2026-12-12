import { useEffect, type ReactNode } from "react";
import { api } from "../../api";
import type { TaggingProgress } from "../../api/bindings/TaggingProgress";
import { Button, IconButton, ProgressBar, Tooltip } from "../../controls";
import { taggingBarText as t } from "../../text/album";
import { openSettings } from "../app/settingsOpen";
import { useAlbumStore } from "./session";
import {
  cancelRuntimeDownload,
  countsKey,
  dismissTaggingBar,
  downloadRuntime,
  hideTaggingLine,
  secondsLeft,
  startTagging,
  taggingAction,
  useTaggingStore,
  workDone,
  type TaggingState,
} from "./tagging";

const restart = () => void taggingAction(() => api().invoke("tagging_restart"));
const retryFailed = () => void taggingAction(() => api().invoke("tagging_retry_failed"));
const pause = (paused: boolean) => () => void taggingAction(() => api().invoke("tagging_pause", { paused }));
const start = () => void taggingAction(() => api().invoke("tagging_start"));

/**
 * What the bar is and what it is doing now, for its tooltip and accessible
 * description (owner's feedback, issue 198): "Photo tagging: describing
 * photos with Florence-2 base, 120 of 2,000 done, about 15 minutes left",
 * or why it is paused or stopped.
 */
export function taggingAbout(p: TaggingProgress, models: TaggingState["models"], since: TaggingState["since"]): string {
  const a = t.about;
  const seen = p.done + p.failed;
  if (p.problem !== null && !p.running && p.runtime_missing) return a.runtimeMissing;
  // Model taggers without the runtime while Local programs keep tagging (issue 298).
  if (p.problem === null && p.runtime_missing) return a.runtimeMissingSome;
  if (p.problem !== null && !p.running) return a.stopped(p.problem);
  if (p.not_working.length > 0 && !p.running) return a.notWorking;
  if (!p.running && p.paused && (seen < p.total || p.step !== null)) {
    const work = p.step?.preparing ? { seen, total: p.total } : workDone(p);
    return a.paused(work.seen, work.total);
  }
  if (!p.running && !p.started && seen < p.total) return a.notStarted(p.total - seen);
  if (!p.running && seen < p.total) return a.waiting(seen, p.total);
  if (!p.running) return a.finished(p.failed);
  const step = p.step;
  if (step !== null) {
    const still = secondsLeft(p, since);
    const doing = step.preparing
      ? a.preparing(a.list(step.taggers), step.done, step.total)
      : a.stepPhotos(a.list(step.taggers), step.done, step.total);
    return (
      a.step(step.number, step.of) +
      doing +
      (p.failed > 0 ? a.failed(p.failed) : "") +
      (still === null ? "" : step.of > 1 ? a.leftInStep(still) : a.left(still))
    );
  }
  const parts = [
    ...(models?.describe != null ? [a.describing(models.describe)] : []),
    ...(models?.keywords != null ? [a.keywords(models.keywords)] : []),
    ...(models?.species != null ? [a.species(models.species)] : []),
  ];
  const doing = parts.length > 0 ? a.list(parts) : a.tagging;
  const left = secondsLeft(p, since);
  return a.running(doing, seen, p.total) + (p.failed > 0 ? a.failed(p.failed) : "") + (left === null ? "" : a.left(left));
}

/** One line of the bar, with its tooltip and the same words as its description. */
function Line({
  about,
  error = false,
  status = true,
  children,
}: {
  about: string;
  error?: boolean;
  /** A line of words is announced and described; the moving bar describes its progress bar instead. */
  status?: boolean;
  children: ReactNode;
}) {
  return (
    <Tooltip text={about} describe={false}>
      <div
        className={`ow-tagging-bar${error ? " ow-tagging-bar--error" : ""}`}
        role={status ? "status" : undefined}
        aria-description={status ? about : undefined}
      >
        {children}
      </div>
    </Tooltip>
  );
}

/**
 * One line under the top bar while an album is open, driven by
 * `tagging_progress` alone (docs/07-tagging.md, "The tagging bar"). The
 * first row of the spec's table that matches wins. Pointing at it shows
 * what it is and what it is doing (issue 198).
 */
export function TaggingBar() {
  const folder = useAlbumStore((s) => s.status?.folder ?? null);
  const p = useTaggingStore((s) => s.progress);
  const hiddenAt = useTaggingStore((s) => s.hiddenAt);
  const models = useTaggingStore((s) => s.models);
  const since = useTaggingStore((s) => s.since);
  const runtime = useTaggingStore((s) => s.runtime);
  const runtimeError = useTaggingStore((s) => s.runtimeError);
  const dismissed = useTaggingStore((s) => folder !== null && s.dismissed.includes(folder));
  useEffect(() => {
    void startTagging();
  }, []);
  if (folder === null || p === null || p.total === 0 || dismissed) return null;
  const about = taggingAbout(p, models, since);
  const dismiss = <IconButton icon="x" label={t.dismiss} onClick={() => void dismissTaggingBar(folder)} />;

  const seen = p.done + p.failed;
  // ONNX Runtime is missing: offer to download it, and fetch it only when asked (issue 227). With
  // Local programs in the list there is no problem and they keep tagging, but the offer still shows
  // (issue 298).
  const stoppedForRuntime = p.problem !== null && !p.running && p.runtime_missing;
  if (stoppedForRuntime || (p.problem === null && p.runtime_missing)) {
    if (runtime !== null) {
      const label = t.runtimeProgress(runtime.received, runtime.total);
      return (
        <Line about={about} status={false}>
          <>
            <div className="ow-tagging-bar__progress">
              <ProgressBar
                label={label}
                name={t.downloadingRuntime}
                value={runtime.total > 0 ? runtime.received : undefined}
                max={runtime.total > 0 ? runtime.total : undefined}
                description={about}
              />
            </div>
            <Button size="sm" onClick={() => void cancelRuntimeDownload()}>
              {t.cancel}
            </Button>
          </>
        </Line>
      );
    }
    return (
      <Line about={about} error={runtimeError !== null}>
        <>
          <span className="ow-tagging-bar__text">
            {runtimeError ?? (stoppedForRuntime ? t.runtimeMissing : t.runtimeMissingSome)}
          </span>
          <Button size="sm" kind="primary" onClick={() => void downloadRuntime()}>
            {t.download}
          </Button>
          <Button size="sm" onClick={restart}>
            {t.tryAgain}
          </Button>
          {/* Local programs are tagging: the bar can still be hidden, which pauses them. */}
          {!stoppedForRuntime && dismiss}
        </>
      </Line>
    );
  }
  if (p.problem !== null && !p.running) {
    const problem = p.problem;
    return (
      <Line about={about} error>
        <>
          <span className="ow-tagging-bar__text">{t.stopped(problem)}</span>
          <Button size="sm" onClick={restart}>
            {t.tryAgain}
          </Button>
        </>
      </Line>
    );
  }
  if (p.not_working.length > 0 && !p.running) {
    return (
      <Line about={about} error>
        <>
          <span className="ow-tagging-bar__text">{t.notWorking}</span>
          <Button size="sm" onClick={() => openSettings("tagging")}>
            {t.settings}
          </Button>
          <Button size="sm" onClick={restart}>
            {t.tryAgain}
          </Button>
        </>
      </Line>
    );
  }
  const paused = !p.running && p.paused && (seen < p.total || p.step !== null);
  // Nothing is tagged until the user asks (owner's feedback on 0.2.4, issue 299).
  if (!p.running && !p.started && !p.paused && seen < p.total) {
    return (
      <Line about={about}>
        <>
          <span className="ow-tagging-bar__text">{t.notStarted(p.total - seen)}</span>
          <Button size="sm" kind="primary" onClick={start}>
            {t.start}
          </Button>
          {dismiss}
        </>
      </Line>
    );
  }
  // Started while the folder is still being read: the bar waits with it.
  if (p.running || paused || (p.started && seen < p.total)) {
    const left = secondsLeft(p, since);
    const work = workDone(p);
    const label =
      (p.step?.preparing ? t.preparing(work.seen, work.total) : t.progress(work.seen, work.total)) +
      (p.step !== null && p.step.of > 1 ? t.stepPart(p.step.number, p.step.of) : "") +
      (left === null ? "" : t.estimatePart(left)) +
      (p.failed > 0 ? t.failedPart(p.failed) : "") +
      (paused ? t.pausedPart : "");
    return (
      <Line about={about} status={false}>
        <>
          <div className="ow-tagging-bar__progress">
            <ProgressBar label={label} name={t.label} value={work.seen} max={work.total} description={about} />
          </div>
          <Button size="sm" onClick={pause(!paused)}>
            {paused ? t.resume : t.pause}
          </Button>
          {dismiss}
        </>
      </Line>
    );
  }
  if (seen === p.total && p.failed > 0 && hiddenAt !== countsKey(p)) {
    return (
      <Line about={about}>
        <>
          <span className="ow-tagging-bar__text">{t.couldNotTag(p.failed)}</span>
          <Button size="sm" onClick={retryFailed}>
            {t.retryFailed}
          </Button>
          <IconButton icon="x" label={t.hide} onClick={hideTaggingLine} />
        </>
      </Line>
    );
  }
  return null;
}
