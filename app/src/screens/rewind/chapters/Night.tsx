import type { CSSProperties } from "react";
import { Dust } from "../../../fx";
import { MothHost, RwCover } from "../parts";
import { glyphs } from "../partsUtil";
import { nightTrack, splitDate } from "../nightTimeline";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";
import { t } from "../../../i18n/t";

export function Night({ chapter, body }: BodyProps<"night">) {
  const [weekday, date] = splitDate(body.date_label);
  const track = nightTrack(body.sessions);
  return (
    <div className="rwa rwa-night">
      <Dust n={50} />
      <div className="rwa-night-top">
        <Reveal className="rwa-night-text rwa-fit" style={{ "--ch": glyphs(date) } as CSSProperties}>
          <span className="rwa-kick">{chapter.kicker}</span>
          {weekday && <span className="rwa-night-day">{weekday}</span>}
          <p className="rwa-night-date rwa-wing">{date}</p>
          <p className="rwa-night-span">
            {body.duration_label} · {body.span_label}
          </p>
        </Reveal>
        <div className="rwa-night-cover">
          <MothHost cover n={14} size={1.6} pad={56} after={0.8} />
          <Reveal kind="tilt" delay={0.2} className="rwa-fill">
            <RwCover cover={body.main} className="rwa-night-art" />
          </Reveal>
        </div>
      </div>
      {track.bars.length > 0 && (
        <div className="rwa-tl" style={{ "--lanes": track.lanes } as CSSProperties}>
          <div className="rwa-tl-ticks" aria-hidden="true">
            {track.ticks.map((tick) => (
              <span key={tick.label} style={{ insetInlineStart: `${tick.x.toFixed(2)}%` }}>
                {tick.label}
              </span>
            ))}
          </div>
          <ol className="rwa-tl-track" aria-label={`${body.date_label}, ${body.duration_label}`}>
            {track.bars.map((b, i) => (
              <Reveal
                key={`${b.session.start}-${b.session.cover.appid}-${i}`}
                as="li"
                kind="growX"
                delay={staggerAt(0.5, i, 0.5)}
                className="rwa-tl-bar"
                style={{ insetInlineStart: `${b.x.toFixed(2)}%`, width: `${b.w.toFixed(2)}%`, "--lane": b.lane, "--c": b.session.cover.appid === body.main.appid ? "var(--k-ffb347, #ffb347)" : "var(--k-a59fbc, #a59fbc)" } as CSSProperties}
              >
                <span className="rwa-tl-name">{b.session.cover.name}</span>
                <span className="rwa-tl-time" title={t("{} to {} · {}", b.session.start, b.session.end, b.session.hours_label)}>
                  {t("{} to {}", b.session.start, b.session.end)}
                  <span className="rwa-tl-dur"> · {b.session.hours_label}</span>
                </span>
              </Reveal>
            ))}
          </ol>
        </div>
      )}
    </div>
  );
}
