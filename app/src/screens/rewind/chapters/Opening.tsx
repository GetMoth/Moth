import type { CSSProperties } from "react";
import { COUNT_UP_MS, CountUp, Dust } from "../../../fx";
import { useRewindActions } from "../actions";
import { MothHost } from "../parts";
import { glyphs } from "../partsUtil";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";
import { num } from "../../../i18n/t";

const STAT_COLOUR: Record<string, string> = { games: "var(--k-ffb347, #ffb347)", nights: "var(--k-c3aeff, #c3aeff)", finished: "var(--k-7fd4c4, #7fd4c4)", platforms: "var(--k-e7a6d8, #e7a6d8)" };

function hoursTarget(headline: string, hours: number): number {
  const n = Number(headline);
  return Number.isFinite(n) ? n : Math.round(hours);
}

export function Opening({ chapter, body }: BodyProps<"opening">) {
  const { replayKey } = useRewindActions();
  const hours = hoursTarget(chapter.headline, body.hours);
  return (
    <div className="rwa rwa-open">
      <Dust n={50} />
      <div className="rwa-open-main">
        <Reveal as="span" className="rwa-kick">
          {chapter.kicker}
        </Reveal>
        <div className="rwa-lit rwa-fit" style={{ "--ch": glyphs(String(hours)) } as CSSProperties}>
          <MothHost heap n={20} size={1.7} pad={64} after={0.3} />
          <Reveal kind="pop" className="rwa-hero-pop">
            <span aria-hidden="true" className="rwa-halo" />
            <p className="rwa-hero rwa-wing">
              <span className="rwa-sr">{body.hours_label}</span>
              <span aria-hidden="true">
                <CountUp to={hours} dur={COUNT_UP_MS} replayKey={replayKey} />
              </span>
            </p>
          </Reveal>
        </div>
        <Reveal as="p" delay={0.6} className="rwa-unit">
          {body.unit}
        </Reveal>
      </div>
      <div className="rwa-stats">
        {body.stats.map((s, i) => (
          <Reveal key={s.key} delay={staggerAt(0.9, i)} className="rwa-stat" style={{ "--c": STAT_COLOUR[s.key] ?? "var(--k-ffb347, #ffb347)" } as CSSProperties}>
            <span className="rwa-stat-n">{num(s.value)}</span>
            <span className="rwa-stat-l">{s.label}</span>
          </Reveal>
        ))}
      </div>
    </div>
  );
}
