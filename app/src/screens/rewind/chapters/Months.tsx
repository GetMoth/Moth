import type { CSSProperties } from "react";
import type { MonthCard } from "../../../bindings/MonthCard";
import { MothHost, RwCover } from "../parts";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";

const STEP = 0.07;

function Column({ card, i }: { card: MonthCard; i: number }) {
  const d = staggerAt(0.1, i, STEP);
  const f = Math.min(1, Math.max(0, card.fraction));
  return (
    <li className="rwa-mo-cell" data-best={card.best} style={{ "--f": f } as CSSProperties}>
      {card.best && <MothHost n={10} size={1.3} pad={36} after={d + 0.4} />}
      <Reveal kind="bigRise" delay={d} className="rwa-mo-col">
        {card.cover ? (
          <RwCover cover={card.cover} className="rwa-mo-cover" />
        ) : (
          <span className="rw-cover rwa-mo-cover rwa-mo-flat" title={card.title}>
            {card.title}
          </span>
        )}
        <span className="rwa-sr">{card.title}</span>
        <span className="rwa-mo-track">
          <span className="rwa-mo-bar">{card.hours_label}</span>
        </span>
        <span className="rwa-mo-name">{card.label}</span>
      </Reveal>
    </li>
  );
}

export function Months({ chapter, body }: BodyProps<"months">) {
  return (
    <div className="rwa rwa-mo">
      <div className="rwa-pd-top rwa-mo-top">
        <div className="rwa-titleblock">
          <Reveal as="span" className="rwa-kick">
            {chapter.kicker}
          </Reveal>
          <Reveal as="h2" delay={0.1} className="rwa-title">
            {chapter.headline}
          </Reveal>
        </div>
        <Reveal as="p" delay={0.9} className="rwa-aside">
          {body.line.map((p, i) => (p.mono ? <span key={i} className="rw-mono-run">{p.text}</span> : p.text))}
        </Reveal>
      </div>
      <ol className="rwa-months" aria-label={chapter.label} style={{ "--n": Math.max(1, body.cards.length) } as CSSProperties}>
        {body.cards.map((c, i) => (
          <Column key={c.month} card={c} i={i} />
        ))}
      </ol>
    </div>
  );
}
