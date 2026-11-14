import type { CSSProperties } from "react";
import type { PodiumGame } from "../../../bindings/PodiumGame";
import { MothHost, RwCover } from "../parts";
import { Reveal } from "../reveal";
import { PODIUM_DELAYS } from "../revealUtil";
import type { BodyProps } from "../types";

const ORDER = [1, 0, 2];
const LOOK = [
  { k: 1, block: 0.82, rank: "var(--k-ffb347, #ffb347)" },
  { k: 0.857, block: 0.625, rank: "var(--k-c3aeff, #c3aeff)" },
  { k: 0.786, block: 0.45, rank: "var(--k-8f6bff, #8f6bff)" },
];
/** Third rises first, then second, then first. */
const delayOf = (i: number) => PODIUM_DELAYS[2 - Math.min(i, 2)]!;

function Pod({ game, i }: { game: PodiumGame; i: number }) {
  const look = LOOK[Math.min(i, 2)]!;
  const first = i === 0;
  const d = delayOf(i);
  return (
    <li className="rwa-pod" data-first={first} style={{ order: ORDER[Math.min(i, 2)], "--k": look.k, "--bh": look.block, "--rc": look.rank } as CSSProperties}>
      <Reveal kind="bigRise" delay={d} className="rwa-pod-head">
        <span className="rwa-pod-name">{game.game.name}</span>
        <span className="rwa-pod-hours">{game.hours_label}</span>
      </Reveal>
      <div className="rwa-slot">
        {first && <MothHost n={12} size={1.5} pad={44} after={d + 0.3} />}
        <Reveal kind="bigRise" delay={d} className="rwa-fill">
          <RwCover cover={game.game} className="rwa-pod-cover" />
        </Reveal>
      </div>
      <Reveal kind="bigRise" delay={d} className="rwa-pod-block">
        <span>{game.rank}</span>
      </Reveal>
    </li>
  );
}

export function Podium({ chapter, body }: BodyProps<"podium">) {
  return (
    <div className="rwa rwa-pd">
      <div className="rwa-pd-top">
        <div className="rwa-titleblock">
          <Reveal as="span" className="rwa-kick">
            {chapter.kicker}
          </Reveal>
          <Reveal as="h2" delay={0.1} className="rwa-title">
            {chapter.headline}
          </Reveal>
        </div>
        <Reveal as="p" delay={0.9} className="rwa-aside">
          {body.line}
        </Reveal>
      </div>
      <ol className="rwa-podium" aria-label={chapter.label}>
        {body.games.slice(0, 3).map((g, i) => (
          <Pod key={g.game.appid} game={g} i={i} />
        ))}
      </ol>
    </div>
  );
}
