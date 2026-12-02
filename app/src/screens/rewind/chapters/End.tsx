import { useEffect, useRef } from "react";
import { Button } from "../../../components/Button";
import { Dust, DotForm } from "../../../fx";
import { useShell } from "../../../shell/context";
import { useRewindActions } from "../actions";
import { RwCover } from "../parts";
import { Reveal } from "../reveal";
import type { BodyProps } from "../types";

const WALL = 40;

export function End({ chapter, body }: BodyProps<"end">) {
  const { replay } = useRewindActions();
  const { closeRewind } = useShell();
  const again = useRef<HTMLButtonElement>(null);
  useEffect(() => again.current?.focus({ preventScroll: true }), []);
  const wall = body.covers.length ? Array.from({ length: WALL }, (_, i) => body.covers[i % body.covers.length]!) : [];
  return (
    <div className="rwa rwc-end">
      <Dust n={50} after={2200} />
      <div className="rwc-end-wall" aria-hidden="true">
        {wall.map((c, i) => (
          <RwCover key={`${c.appid}-${i}`} cover={c} className="rwc-end-cover" />
        ))}
      </div>
      <div className="rwc-end-stage">
        <div className="rwc-end-mark">
          <span aria-hidden="true" className="rwc-end-halo" />
          <div className="rwc-end-dots">
            <DotForm spec gap={2} across={46} dot={0.46} inset={0.1} pace={1.9} />
          </div>
        </div>
        <Reveal as="span" delay={0.4} className="rwc-end-word">
          moth
        </Reveal>
        <Reveal as="span" delay={0.55} className="rwc-end-tag">
          {body.tagline}
        </Reveal>
        <Reveal as="h2" delay={0.7} className="rwc-end-title rwa-wing">
          {chapter.headline}
        </Reveal>
        <Reveal as="span" delay={0.8} className="rwc-end-tag rwc-end-farewell">
          {body.farewell}
        </Reveal>
        <Reveal delay={0.9} className="rwc-end-actions">
          <Button ref={again} variant="primary" icon="arrow-counter-clockwise" onClick={replay}>
            {body.watch_again}
          </Button>
          <Button variant="secondary" onClick={closeRewind}>
            {body.back}
          </Button>
        </Reveal>
      </div>
    </div>
  );
}
