import type { CSSProperties } from "react";
import type { YoyRow } from "../../../bindings/YoyRow";
import { MothHost } from "../parts";
import { glyphs } from "../partsUtil";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";
import { t } from "../../../i18n/t";

const TEAL = "127,212,196";
const CREAM = "255,241,214";
const KEY_COLOUR: Record<string, string> = { hours: "var(--k-ffd08c, #ffd08c)", finished: "var(--k-7fd4c4, #7fd4c4)" };
const pct = (f: number) => `${(Math.min(1, Math.max(0, f)) * 100).toFixed(1)}%`;
const colourOf = (r: YoyRow) => (r.down ? "var(--k-fff1d6, #fff1d6)" : (KEY_COLOUR[r.key] ?? "var(--k-c3aeff, #c3aeff)"));

export function YearOnYear({ chapter, body }: BodyProps<"year_on_year">) {
  const tone = body.negative ? CREAM : TEAL;
  return (
    <div className="rwa rwc-yoy" data-negative={body.negative}>
      <div className="rwc-yoy-lead">
        <Reveal as="span" className="rwa-kick rwc-teal">
          {chapter.kicker}
        </Reveal>
        <div className="rwa-fit rwc-fit" style={{ "--ch": glyphs(body.big) } as CSSProperties}>
          <div className="rwc-lit">
            <MothHost heap n={16} size={1.6} pad={56} rgb={tone} after={0.4} />
            <Reveal kind="pop" delay={0.2} className="rwc-pop">
              <p className="rwc-hero rwc-yoy-big">{body.big}</p>
            </Reveal>
          </div>
        </div>
        <Reveal as="h2" delay={0.5} className="rwc-title">
          {body.line}
        </Reveal>
        <Reveal as="p" delay={0.7} className="rwc-note">
          {body.sub_line ?? t("{} against {}, over the same days.", body.this_label, body.last_label)}
        </Reveal>
      </div>
      <div className="rwc-yoy-chart">
        <Reveal as="div" delay={0.3} className="rwc-legend">
          <span>
            <i data-last aria-hidden="true" />
            {body.last_label}
          </span>
          <span>
            <i aria-hidden="true" />
            {body.this_label}
          </span>
        </Reveal>
        {body.rows.map((r, i) => (
          <div key={r.key} className="rwc-yoy-row" data-down={r.down} style={{ "--c": colourOf(r) } as CSSProperties}>
            <Reveal as="div" delay={staggerAt(0.5, i, 0.14)} className="rwc-yoy-head">
              <span className="rwc-yoy-label">{r.label}</span>
              <span className="rwc-yoy-values">
                <span className="rwc-yoy-last">{r.last_label}</span>
                <span className="rwc-yoy-this">{r.this_label}</span>
                {r.delta_label && (
                  <span className="rwc-yoy-delta" data-down={r.down}>
                    {r.delta_label}
                  </span>
                )}
              </span>
            </Reveal>
            <div className="rwc-yoy-bars" aria-hidden="true">
              <Reveal as="div" kind="fade" delay={staggerAt(0.5, i, 0.14)} className="rwc-yoy-out" style={{ width: pct(r.last_fraction) }} />
              <Reveal as="div" kind="growX" delay={staggerAt(0.8, i, 0.14)} className="rwc-yoy-lit" style={{ width: pct(r.this_fraction) }} />
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
