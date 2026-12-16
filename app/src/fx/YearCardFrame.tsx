import "../styles/fx.css";
import type { PointerEvent, ReactNode } from "react";
import { useReducedMotion } from "./useReducedMotion";
import { MothSwarm } from "./MothSwarm";
import { StatWaves } from "./StatWaves";
import { useThemeSpec } from "../themes";
import { t } from "../i18n/t";

export type YearCardFrameProps = {
  wall?: string[];
  label?: string;
  children: ReactNode;
};

const pct = (v: number) => `${(v * 100).toFixed(1)}%`;

export function YearCardFrame({ wall = [], label, children }: YearCardFrameProps) {
  const still = useReducedMotion();
  const spec = useThemeSpec();
  const framed = spec.yearCardFx === "frame";

  const move = (e: PointerEvent<HTMLElement>) => {
    if (still) return;
    const el = e.currentTarget;
    const r = el.getBoundingClientRect();
    const x = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width));
    const y = Math.max(0, Math.min(1, (e.clientY - r.top) / r.height));
    el.style.setProperty("--mx", pct(x));
    el.style.setProperty("--my", pct(y));
    el.style.setProperty("--hx", pct(x));
    el.style.setProperty("--hy", pct(y));
    el.style.setProperty("--ho", ".5");
  };

  const leave = (e: PointerEvent<HTMLElement>) => {
    const el = e.currentTarget;
    el.style.setProperty("--ho", ".3");
    el.style.setProperty("--mx", "18%");
    el.style.setProperty("--my", "0%");
    el.style.setProperty("--hx", "30%");
  };

  return (
    <section aria-label={label ?? t("Profile")} className="fx-year" data-still={still} onPointerMove={move} onPointerLeave={leave}>
      <div aria-hidden="true" className="fx-year-foil" />
      <div className="fx-year-card">
        <div aria-hidden="true" className="fx-year-layer fx-year-wall">
          {wall.map((bg, i) => (
            <span key={i} style={{ backgroundImage: bg }} />
          ))}
        </div>
        <div aria-hidden="true" className="fx-year-layer fx-year-wash" />
        <div aria-hidden="true" className="fx-year-layer fx-year-holo" />
        <div aria-hidden="true" className="fx-year-layer fx-year-light" />
        {framed && (
          <span aria-hidden="true" className="fx-year-layer fx-year-fx">
            <MothSwarm pad={2} size={1.6} over />
          </span>
        )}
        <div className="fx-year-body">{children}</div>
        {spec.effect === "cassette" && <StatWaves />}
      </div>
    </section>
  );
}
