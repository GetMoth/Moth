import type { CSSProperties } from "react";
import { MothHost } from "../parts";
import { glyphs } from "../partsUtil";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";

const clamp01 = (n: number) => Math.min(1, Math.max(0, Number.isFinite(n) ? n : 0));

export function Rhythm({ chapter, body }: BodyProps<"rhythm">) {
  return (
    <div className="rwa rwb-rh">
      <div className="rwb-rh-top">
        <div className="rwb-rh-lit rwa-fit" style={{ "--ch": glyphs(body.peak_label) } as CSSProperties}>
          <Reveal as="span" className="rwa-kick">
            {chapter.kicker}
          </Reveal>
          <div className="rwb-rh-hero">
            <MothHost heap n={16} size={1.6} pad={60} after={0.4} />
            <Reveal kind="pop" delay={0.1}>
              <span aria-hidden="true" className="rwa-halo" />
              <p className="rwa-hero rwa-wing">{body.peak_label}</p>
            </Reveal>
          </div>
          <h2 className="rwa-sr">{chapter.headline}</h2>
        </div>
        <div className="rwb-rh-text">
          <Reveal as="p" delay={0.7} className="rwa-aside">
            {body.line.map((p, i) => (p.mono ? <span key={i} className="rw-mono-run">{p.text}</span> : p.text))}
          </Reveal>
          {body.streak && (
            <Reveal as="p" delay={0.9} className="rwa-aside rwb-rh-streak">
              {body.streak.map((p, i) => (p.mono ? <span key={i} className="rw-mono-run">{p.text}</span> : p.text))}
            </Reveal>
          )}
        </div>
      </div>
      <div className="rwb-rh-charts">
        <figure className="rwb-chart rwb-chart-hours" aria-label={chapter.kicker}>
          <div className="rwb-bars" style={{ "--n": body.hours.length } as CSSProperties}>
            {body.hours.map((h, i) => (
              <div key={h.hour} className="rwb-col" title={h.tip} data-peak={h.peak} style={{ "--f": clamp01(h.fraction) } as CSSProperties}>
                <Reveal kind="growY" delay={staggerAt(0.3, i, 0.03)} className="rwb-bar" />
              </div>
            ))}
          </div>
          <div className="rwb-ticks" style={{ "--n": body.hours.length } as CSSProperties}>
            {body.hours.map((h) => (
              <span key={h.hour} data-skip={h.hour % 3 !== 0}>
                {String(h.hour).padStart(2, "0")}
              </span>
            ))}
          </div>
        </figure>
        <figure className="rwb-chart rwb-chart-week">
          <div className="rwb-bars rwb-bars-week" style={{ "--n": body.week.length } as CSSProperties}>
            {body.week.map((d, i) => (
              <div key={d.label} className="rwb-col" title={d.tip} data-best={d.best || d.label === body.top_night} style={{ "--f": clamp01(d.scale) } as CSSProperties}>
                <Reveal kind="growY" delay={staggerAt(0.6, i, 0.1)} className="rwb-bar">
                  <span className="rwb-bar-v">{d.hours_label}</span>
                </Reveal>
              </div>
            ))}
          </div>
          <div className="rwb-ticks rwb-ticks-week" style={{ "--n": body.week.length } as CSSProperties}>
            {body.week.map((d) => (
              <span key={d.label}>{d.label}</span>
            ))}
          </div>
        </figure>
      </div>
    </div>
  );
}
