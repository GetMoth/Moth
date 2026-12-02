import type { CSSProperties } from "react";
import { useRewindActions } from "../actions";
import { CountedLabel, MothHost, RwCover } from "../parts";
import { glyphs, splitLabel } from "../partsUtil";
import { Reveal } from "../reveal";
import type { BodyProps } from "../types";

const STICKER_AT = 1.1;

export function NumberOne({ chapter, body }: BodyProps<"number_one">) {
  const { replayKey } = useRewindActions();
  const parts = splitLabel(body.hours_label);
  const figure = parts ? parts.value.toFixed(parts.decimals) : body.hours_label;
  return (
    <div className="rwa rwa-one">
      <Reveal kind="slide" className="rwa-one-cover">
        <RwCover cover={body.game} className="rwa-one-art" />
      </Reveal>
      <div className="rwa-sticker">
        <MothHost heap n={14} size={1.5} pad={56} after={STICKER_AT} />
        <Reveal kind="sticker" delay={STICKER_AT} className="rwa-sticker-face rwa-wing-fill">
          #1
        </Reveal>
      </div>
      <Reveal as="div" delay={0.3} className="rwa-one-text rwa-fit" style={{ "--ch": glyphs(figure) } as CSSProperties}>
        <span className="rwa-kick">{chapter.kicker}</span>
        <h2 className="rwa-one-name">{body.game.name}</h2>
        <p className="rwa-one-hours">
          <CountedLabel label={body.hours_label} replayKey={replayKey} />
        </p>
        <p className="rwa-one-share">{body.share_label}</p>
      </Reveal>
    </div>
  );
}
