import { useEffect, useId, useRef, useState } from "react";
import { t } from "../../i18n/t";
import type { PriceItem } from "./pricesView";
import { at, DAY, money, strengthStyle } from "./wishMath";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const H = 84;
const PAD = { l: 8, r: 64, t: 10, b: 22 };

function useWidth(initial: number) {
  const box = useRef<HTMLDivElement>(null);
  const [W, setW] = useState(initial);
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const fit = () => setW(Math.max(120, Math.round(el.clientWidth)));
    fit();
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(fit);
    ro?.observe(el);
    return () => ro?.disconnect();
  }, []);
  return [box, W] as const;
}

/** The cheapest price over the last year as a step line on the theme gradient: bright where it was low, quiet at full price. */
export function PriceChart({ item, today }: { item: PriceItem; today: string }) {
  const { history, regular } = item;
  const [box, W] = useWidth(520);
  const gid = useId().replace(/:/g, "");
  const end = at(today);
  const start = Math.max(at(history[0]![0]), end - 365 * DAY);
  const prices = history.map(([, p]) => p);
  const max = Math.max(...prices);
  const min = Math.min(...prices);
  const now = prices[prices.length - 1]!;
  const x = (ms: number) => PAD.l + ((Math.max(ms, start) - start) / Math.max(end - start, DAY)) * (W - PAD.l - PAD.r);
  const lo = min * 0.6;
  const y = (p: number) => PAD.t + (1 - (p - lo) / (max * 1.04 - lo)) * (H - PAD.t - PAD.b);
  let d = "";
  history.forEach(([date, p], i) => {
    const px = x(at(date));
    d += i === 0 ? `M${px},${y(p)}` : `H${px}V${y(p)}`;
  });
  d += `H${x(end)}`;
  const area = `${d}V${H - PAD.b}H${x(at(history[0]![0]))}Z`;
  const every = end - start < 200 * DAY ? 1 : 3;
  const ticks: { x: number; label: string }[] = [];
  for (let m = new Date(start); m.getTime() <= end; m.setUTCMonth(m.getUTCMonth() + 1, 1)) {
    if (m.getTime() < start) continue;
    if (m.getUTCMonth() % every === 0) ticks.push({ x: x(m.getTime()), label: m.getUTCMonth() === 0 ? String(m.getUTCFullYear()) : MONTHS[m.getUTCMonth()]! });
  }
  return (
    <div ref={box} className="tn-wish-chartbox" style={strengthStyle(item.strength)}>
      <svg className="tn-wish-chart" width={W} height={H} viewBox={`0 0 ${W} ${H}`} role="img" aria-label={[t("Price over the last year"), t("Lowest {}", money(min)), t("Now {}", money(now)), item.regular_text].join(". ")}>
        <defs>
          <linearGradient id={`deal${gid}`} gradientUnits="userSpaceOnUse" x1="0" x2="0" y1={y(min)} y2={y(Math.max(regular, max))}>
            <stop offset="0" style={{ stopColor: "var(--c-highlight)" }} />
            <stop offset="0.45" style={{ stopColor: "var(--c-violet)" }} />
            <stop offset="1" style={{ stopColor: "var(--c-text-3)" }} />
          </linearGradient>
        </defs>
        {ticks.map((k) => (
          <g key={k.x}>
            <line className="tn-wish-grid" x1={k.x} x2={k.x} y1={PAD.t} y2={H - PAD.b} />
            <text className="tn-wish-axis" x={k.x} y={H - 6} textAnchor="middle">
              {k.label}
            </text>
          </g>
        ))}
        <line className="tn-wish-base" x1={PAD.l} x2={W - PAD.r} y1={H - PAD.b} y2={H - PAD.b} />
        <path className="tn-wish-area" d={area} style={{ fill: `url(#deal${gid})`, opacity: 0.12 }} />
        <line className="tn-wish-lowline" x1={PAD.l} x2={W - PAD.r} y1={y(min)} y2={y(min)} />
        <text className="tn-wish-axis tn-wish-lowlabel" x={W - PAD.r + 6} y={y(min) + 4}>
          {money(min)}
        </text>
        {y(min) - y(max) > 14 && (
          <text className="tn-wish-axis" x={W - PAD.r + 6} y={y(max) + 4}>
            {money(max)}
          </text>
        )}
        <path className="tn-wish-line" d={d} style={{ stroke: `url(#deal${gid})`, strokeWidth: 2.5 }} />
        <circle className="tn-wish-now" cx={x(end)} cy={y(now)} r={4.5} />
      </svg>
    </div>
  );
}

/** Where today's price sits from the lowest ever to the regular price, on the theme gradient, with both ends labelled. */
export function PriceMeter({ item }: { item: PriceItem }) {
  return (
    <div className="tn-wish-meter" style={strengthStyle(item.strength)}>
      <div className="tn-wish-meter-track">
        <span className="tn-wish-meter-mark" style={{ left: `${item.meter * 100}%` }} />
      </div>
      <div className="tn-wish-meter-scale">
        <span>{item.lowest_text}</span>
        <span>{item.regular_text}</span>
      </div>
    </div>
  );
}
