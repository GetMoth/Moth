import type { CSSProperties } from "react";
import { COUNT_UP_MS, CountUp } from "../../../fx";
import { useRewindActions } from "../actions";
import { MothHost, RwCover } from "../parts";
import { glyphs, splitHeadline } from "../partsUtil";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";

const GOLD = "255,208,140";

export function Achievements({ chapter, body }: BodyProps<"achievements">) {
  const { replayKey } = useRewindActions();
  const [big, rest] = splitHeadline(chapter.headline);
  const count = Number(big);
  const counted = Number.isInteger(count) && count >= 0;
  return (
    <div className="rwa rwc-ach">
      <div className="rwc-ach-lead">
        <Reveal as="span" className="rwa-kick">
          {chapter.kicker}
        </Reveal>
        <h2 className="rwa-sr">{chapter.headline}</h2>
        <div className="rwa-fit rwc-fit" style={{ "--ch": glyphs(big) } as CSSProperties}>
          <div className="rwc-lit">
            <MothHost heap n={16} size={1.6} pad={56} rgb={GOLD} after={0.3} />
            <Reveal kind="pop" delay={0.1} className="rwc-pop">
              <span aria-hidden="true" className="rwc-halo" style={{ "--halo": `var(--rw-gold, ${GOLD})` } as CSSProperties} />
              <p aria-hidden="true" className="rwc-hero rwc-gold">
                {counted ? <CountUp to={count} dur={COUNT_UP_MS} replayKey={replayKey} /> : big}
              </p>
            </Reveal>
          </div>
        </div>
        {rest && (
          <Reveal as="p" delay={0.5} className="rwc-title" aria-hidden="true">
            {rest}
          </Reveal>
        )}
        <Reveal as="p" delay={0.7} className="rwc-note">
          {body.line}
        </Reveal>
      </div>
      <ul className="rwc-ach-list">
        {body.games.map((g, i) => (
          <Reveal as="li" key={g.game.appid} delay={staggerAt(0.5, i, 0.12)} className="rwc-ach-row" data-perfect={g.fraction >= 1}>
            <RwCover cover={g.game} className="rwc-ach-cover" />
            <div className="rwc-ach-body">
              <span className="rwc-ach-name">{g.game.name}</span>
              <span className="rwc-track" aria-hidden="true">
                <Reveal as="div" kind="growX" delay={staggerAt(0.7, i, 0.12)} style={{ width: `${(Math.min(1, Math.max(0, g.fraction)) * 100).toFixed(1)}%` }} />
              </span>
              <span className="rwc-mono">
                {g.tally} · {g.line}
              </span>
            </div>
          </Reveal>
        ))}
      </ul>
    </div>
  );
}
