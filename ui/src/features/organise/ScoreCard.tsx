import { useEffect, useId, useState } from "react";
import { api } from "../../api";
import type { ScoreBreakdown } from "../../api/bindings/ScoreBreakdown";
import { Icon } from "../../icons";
import { organiseText as t } from "../../text/organise";
import "./ScoreCard.css";

/** Signed points with a real minus sign (U+2212): "+28", "−10". */
export function signed(points: number): string {
  return points < 0 ? `−${-points}` : `+${points}`;
}

/** A total with a real minus sign when it is below zero. */
function plain(total: number): string {
  return total < 0 ? `−${-total}` : String(total);
}

/** The class that draws a number below zero in red (`--score-minus`, owner's feedback, issue 168). */
function minus(n: number): string {
  return n < 0 ? " ow-score-card__points--minus" : "";
}

/**
 * The score card at the top of the details panel (docs/05-organising.md,
 * "The score card"): "Photo score" and the total. Hovering or focusing it
 * opens "What made this score", one row per line. Read from `photo_score`
 * again whenever the photo's details are read again (`revision`). A
 * starred photo shows a gold star left of the total (owner's feedback on
 * 0.2.2, issue 263).
 */
export function ScoreCard({ id, revision, starred = false }: { id: number; revision: number; starred?: boolean }) {
  const [score, setScore] = useState<ScoreBreakdown | null>(null);
  const [open, setOpen] = useState(false);
  const popup = useId();

  useEffect(() => {
    let live = true;
    api()
      .invoke("photo_score", { id })
      .then((s) => live && setScore(s))
      .catch(() => live && setScore(null));
    return () => {
      live = false;
    };
  }, [id, revision]);

  if (score === null) return null;
  return (
    <div
      className="ow-score-card"
      tabIndex={0}
      aria-describedby={open ? popup : undefined}
      onMouseEnter={() => setOpen(true)}
      onMouseLeave={() => setOpen(false)}
      onFocus={() => setOpen(true)}
      onBlur={() => setOpen(false)}
      data-testid="score-card"
    >
      <span className="ow-score-card__title">{t.card.title}</span>
      {starred && (
        <span className="ow-score-card__star" role="img" aria-label={t.card.starred}>
          <Icon name="star-filled" />
        </span>
      )}
      <span className={`ow-score-card__total${minus(score.total)}`}>{plain(score.total)}</span>
      {!score.analysed && <span className="ow-score-card__reading">{t.card.reading}</span>}
      {open && (
        <div className="ow-score-card__popup" id={popup} role="tooltip">
          <div className="ow-score-card__heading">{t.card.breakdown}</div>
          <table className="ow-score-card__lines">
            <tbody>
              {score.lines.map((line) => (
                <tr key={line.label}>
                  <th scope="row">{line.label}</th>
                  <td className="ow-score-card__why">{line.why}</td>
                  <td className={`ow-score-card__points ow-score-card__points--${line.points < 0 ? "minus" : "plus"}`}>
                    {signed(line.points)}
                  </td>
                </tr>
              ))}
              {!score.analysed && (
                <tr>
                  <td colSpan={3} className="ow-score-card__why">
                    {t.card.notAnalysed}
                  </td>
                </tr>
              )}
              {score.remeasure && (
                <tr>
                  <td colSpan={3} className="ow-score-card__why">
                    {t.card.remeasure}
                  </td>
                </tr>
              )}
              <tr className="ow-score-card__sum">
                <th scope="row">{t.card.total}</th>
                <td />
                <td className={`ow-score-card__points${minus(score.total)}`}>{plain(score.total)}</td>
              </tr>
            </tbody>
          </table>
          <div className="ow-score-card__footer">{t.card.footer}</div>
        </div>
      )}
    </div>
  );
}
