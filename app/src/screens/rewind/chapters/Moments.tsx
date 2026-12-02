import type { CSSProperties } from "react";
import { COUNT_UP_MS, CountUp } from "../../../fx";
import { useRewindActions } from "../actions";
import { MothHost } from "../parts";
import { glyphs } from "../partsUtil";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";

const LAVENDER = "195,174,255";

export function Moments({ chapter, body }: BodyProps<"moments">) {
  const { replayKey } = useRewindActions();
  const n = body.items.length;
  return (
    <div className="rwa rwc-mo">
      <div className="rwc-mo-lead">
        <Reveal as="span" className="rwa-kick">
          {chapter.kicker}
        </Reveal>
        {n > 0 && (
          <div className="rwa-fit rwc-fit" style={{ "--ch": glyphs(String(n)) } as CSSProperties}>
            <div className="rwc-lit">
              <MothHost heap n={16} size={1.6} pad={56} rgb={LAVENDER} after={0.3} />
              <Reveal kind="pop" delay={0.1} className="rwc-pop">
                <span aria-hidden="true" className="rwc-halo" style={{ "--halo": `var(--rw-lavender, ${LAVENDER})` } as CSSProperties} />
                <p className="rwc-hero rwc-lavender">
                  <span className="rwa-sr">{body.count_label}</span>
                  <span aria-hidden="true">
                    <CountUp to={n} dur={COUNT_UP_MS} replayKey={replayKey} />
                  </span>
                </p>
              </Reveal>
            </div>
          </div>
        )}
        <Reveal as="h2" delay={0.5} className="rwc-title">
          {chapter.headline}
        </Reveal>
      </div>
      <ol className="rwc-mo-list">
        {body.items.map((m, i) => (
          <Reveal as="li" key={m.date + i} delay={staggerAt(0.4, i, 0.12)} className="rwc-mo-item">
            <span aria-hidden="true" className="rwc-mo-dot" />
            <span className="rwc-mono">{m.date_label}</span>
            <span className="rwc-mo-text">{m.text}</span>
          </Reveal>
        ))}
      </ol>
    </div>
  );
}
