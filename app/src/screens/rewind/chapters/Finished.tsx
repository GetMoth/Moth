import type { CSSProperties } from "react";
import { COUNT_UP_MS, CountUp } from "../../../fx";
import { useRewindActions } from "../actions";
import { MothHost, RwCover } from "../parts";
import { splitHeadline } from "../partsUtil";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";

const STEP = 0.1;

export function Finished({ chapter, body }: BodyProps<"finished">) {
  const { replayKey } = useRewindActions();
  const [big, rest] = splitHeadline(chapter.headline);
  const count = Number(big);
  const counted = Number.isInteger(count) && count >= 0;
  const n = body.games.length;
  const last = n - 1;
  const cols = n <= 12 ? Math.max(1, n) : Math.ceil(n / 2);
  const litAt = staggerAt(0.5, last, STEP) + 0.5;
  return (
    <div className="rwa rwb-fn">
      <div className="rwb-fn-top">
        <div className="rwb-fn-lead">
          <Reveal as="span" className="rwa-kick">
            {chapter.kicker}
          </Reveal>
          <h2 className="rwb-fn-title">
            <Reveal as="span" kind="pop" className="rwb-fn-big">
              {counted ? (
                <>
                  <span className="rwa-sr">{big}</span>
                  <span aria-hidden="true">
                    <CountUp to={count} dur={COUNT_UP_MS} replayKey={replayKey} />
                  </span>
                </>
              ) : (
                big
              )}
            </Reveal>
            {rest && (
              <Reveal as="span" delay={0.2} className="rwb-fn-rest">
                {rest}
              </Reveal>
            )}
          </h2>
        </div>
        {body.note && (
          <Reveal as="p" delay={1.1} className="rwb-fn-note">
            {body.note}
          </Reveal>
        )}
      </div>
      <ol className="rwb-fn-list" style={{ "--cols": cols } as CSSProperties}>
        {body.games.map((g, i) => {
          const lit = i === last;
          return (
            <li key={`${g.cover.appid}-${i}`} className="rwb-fn-item" data-lit={lit}>
              {lit && <MothHost n={12} size={1.4} pad={44} after={litAt} />}
              <Reveal kind="bigRise" delay={staggerAt(0.5, i, STEP)} className="rwb-fn-card">
                <RwCover cover={g.cover} className="rwb-fn-cover" />
                <span className="rwb-fn-date">{g.date_label}</span>
                <span className="rwb-fn-hours">{g.hours_label}</span>
              </Reveal>
            </li>
          );
        })}
      </ol>
    </div>
  );
}
