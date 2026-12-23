import { useEffect, useRef, type CSSProperties } from "react";
import type { ChosenRelease } from "../../bindings/ChosenRelease";
import type { PlanRelease } from "../../bindings/PlanRelease";
import type { ReleaseOption } from "../../bindings/ReleaseOption";
import type { ReleaseTrack } from "../../bindings/ReleaseTrack";
import { Button } from "../../components/Button";
import { coverImage, useCoverUrlsVersion } from "../../components/coverImage";
import { cx } from "../../components/cx";
import { useLineNav } from "../../pad/useLineNav";
import { t } from "../../i18n/t";

const NEAR = 0.25;

function Cover({ appid, name, large }: { appid: string; name: string; large?: boolean }) {
  useCoverUrlsVersion();
  return <span className={cx("cd-rl-cover", large && "cd-rl-cover-large")} aria-hidden="true" style={{ backgroundImage: coverImage(name, appid) }} />;
}

const at = (fraction: number): CSSProperties => ({ insetInlineStart: `${fraction * 100}%` });

/** Today to the finish date to the release. Rust gives the fractions and words; only where the labels sit is decided here. */
export function ReleaseTrackView({ track }: { track: ReleaseTrack }) {
  const { done_fraction: done, end_fraction: end, late } = track;
  const gap = late ? { insetInlineStart: `${end * 100}%`, width: `${(done - end) * 100}%` } : { insetInlineStart: `${done * 100}%`, width: `${(end - done) * 100}%` };
  const close = Math.abs(end - done) < NEAR;
  return (
    <div className="cd-rl-track" data-late={late} role="img" aria-label={`${track.today_label}, ${track.done_label}, ${track.end_label}`}>
      <span className="cd-rl-rail" />
      <span className="cd-rl-fill" style={{ width: `${Math.min(done, end) * 100}%` }} />
      <span className="cd-rl-gap" style={gap} />
      <span className="cd-rl-today" />
      <span className="cd-rl-pin" style={at(end)} />
      <span className="cd-rl-dot" style={at(done)} />
      <span className="cd-rl-labels" aria-hidden="true">
        {done >= NEAR && <span className="cd-rl-label" style={{ insetInlineStart: 0 }}>{track.today_label}</span>}
        {close ? (
          <span className="cd-rl-label" data-edge="end" style={{ insetInlineStart: "100%" }}>
            {late ? `${track.end_label} · ${track.done_label}` : `${track.done_label} · ${track.end_label}`}
          </span>
        ) : (
          <>
            <span className="cd-rl-label" data-edge={done > 0.85 ? "end" : done < NEAR ? "start" : undefined} style={at(done)}>
              {track.done_label}
            </span>
            <span className="cd-rl-label" data-edge={end > 0.85 ? "end" : undefined} style={at(end)}>
              {track.end_label}
            </span>
          </>
        )}
      </span>
    </div>
  );
}

function Moved({ chosen, onSeen }: { chosen: ChosenRelease; onSeen: () => void }) {
  const said = useRef<string | null>(null);
  const text = chosen.moved?.text ?? null;
  useEffect(() => {
    if (!text || said.current === text) return;
    said.current = text;
    onSeen();
  }, [text, onSeen]);
  if (!chosen.moved) return null;
  return (
    <div className="cd-rl-moved" role="status">
      <span>{chosen.moved.text}</span>
      <small>{chosen.moved.source}</small>
    </div>
  );
}

/** The chosen release: what it is, the track, and the one-time note when its date moved. */
export function ReleaseChosen({ chosen, onSeen, onChange, onClear }: { chosen: ChosenRelease; onSeen: () => void; onChange?: () => void; onClear?: () => void }) {
  return (
    <div className="cd-rl-chosen">
      <div className="cd-rl-who">
        <Cover appid={chosen.appid} name={chosen.name} large />
        <span className="cd-rl-text">
          <b data-date={chosen.has_date ? undefined : "true"}>{chosen.title}</b>
          <small>
            {chosen.has_date ? (
              <>
                <span className="cd-rl-date">{chosen.date_label}</span> · {chosen.sub}
              </>
            ) : (
              chosen.sub
            )}
          </small>
        </span>
        {(onChange || onClear) && (
          <span className="cd-rl-acts">
            {onChange && (
              <Button variant="ghost" className="cd-clear" onClick={onChange}>
                {t("Change")}
              </Button>
            )}
            {onClear && (
              <Button variant="ghost" className="cd-clear" onClick={onClear}>
                {t("Clear")}
              </Button>
            )}
          </span>
        )}
      </div>
      {chosen.track && <ReleaseTrackView track={chosen.track} />}
      <Moved chosen={chosen} onSeen={onSeen} />
    </div>
  );
}

function OptionText({ option }: { option: ReleaseOption }) {
  return (
    <>
      <Cover appid={option.appid} name={option.name} />
      <span className="cd-rl-text">
        <b>{option.name}</b>
        <small>{option.when_label}</small>
      </span>
      <span className="cd-rl-right">
        <span className="cd-rl-date">{option.date_label}</span>
        {option.verdict && <small data-tone={option.verdict.tone}>{option.verdict.label}</small>}
      </span>
    </>
  );
}

/** Wishlist games with a date, soonest first. A game with no date shows but cannot be picked. */
export function ReleaseOptions({ release, onPick }: { release: PlanRelease; onPick: (appid: string) => void }) {
  return (
    <div className="cd-rl-options" role="radiogroup" aria-label={release.release_label}>
      {release.options.map((o) => (
        <button key={o.appid} type="button" role="radio" className="cd-rl-option" aria-checked={release.chosen?.appid === o.appid} aria-disabled={!o.pickable || undefined} disabled={!o.pickable} onClick={() => onPick(o.appid)}>
          <OptionText option={o} />
        </button>
      ))}
    </div>
  );
}

/** The TV's second chip row, shown after "Before a release…". */
export function ReleaseChips({ release, onPick }: { release: PlanRelease; onPick: (appid: string) => void }) {
  const root = useRef<HTMLDivElement>(null);
  useLineNav(root, "x");
  useEffect(() => {
    const el = root.current;
    (el?.querySelector<HTMLElement>("[aria-checked='true'][data-line-item]") ?? el?.querySelector<HTMLElement>("[data-line-item]"))?.focus();
  }, []);
  return (
    <div ref={root} className="pad-days pad-finish cd-rl-chips" role="radiogroup" aria-label={release.release_label}>
      {release.options.map((o) => (
        <button key={o.appid} type="button" role="radio" className="pad-day cd-rl-chip" data-line-item={o.pickable ? "" : undefined} aria-checked={release.chosen?.appid === o.appid} aria-disabled={!o.pickable || undefined} disabled={!o.pickable} onClick={() => onPick(o.appid)}>
          <Cover appid={o.appid} name={o.name} large />
          <span className="cd-rl-text">
            <b>{o.name}</b>
            <span className="pad-day-sub">{o.date_label}</span>
            {o.verdict ? <small data-tone={o.verdict.tone}>{o.verdict.label}</small> : <small>{o.when_label}</small>}
          </span>
        </button>
      ))}
    </div>
  );
}
