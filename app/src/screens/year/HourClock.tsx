import type { HourChart } from "../../bindings/HourChart";
import "../../styles/year-overview-time.css";
import { ChartCard } from "./ChartCard";
import { usePhone } from "../../shell/usePhonePlatform";
import { fromTip, useChartStop } from "./chartFocus";
import { CLOCK_TICKS, wedgePath } from "./geometry";
import { t } from "../../i18n/t";


function Clock({ chart }: { chart: HourChart }) {
  const stop = useChartStop();
  const phone = usePhone();
  return (
    <svg className="yr-clock" viewBox={phone ? "0 0 260 260" : "-16 -16 292 292"} role="img" aria-label={t("{} Peak hour {}.", chart.note, chart.peak_label)}>
      <defs>
        <radialGradient id="yr-clock-fill" gradientUnits="userSpaceOnUse" cx="130" cy="130" r="124">
          <stop offset=".36" style={{ stopColor: "var(--k-3d2a80, #3d2a80)" }} />
          <stop offset=".6" style={{ stopColor: "var(--k-8f6bff, #8f6bff)" }} />
          <stop offset=".82" style={{ stopColor: "var(--k-e38fa0, #e38fa0)" }} />
          <stop offset="1" style={{ stopColor: "var(--k-ffb347, #ffb347)" }} />
        </radialGradient>
      </defs>
      <circle cx="130" cy="130" r="44" className="yr-clock-ring" />
      <circle cx="130" cy="130" r="122" className="yr-clock-dots" />
      {chart.hours.map((h) => (
        <path key={h.hour} d={wedgePath(h.hour, h.fraction)} fill="url(#yr-clock-fill)" data-peak={h.peak} data-empty={h.fraction === 0} {...stop("hours", h.hour, fromTip(h.tip))}>
          <title>{h.tip}</title>
        </path>
      ))}
      {CLOCK_TICKS.map((tick) => (
        <text key={tick.label} x={tick.x} y={tick.y} textAnchor="middle" dominantBaseline="middle" className="yr-clock-tick">
          {tick.label}
        </text>
      ))}
      <text x="130" y="124" textAnchor="middle" className="yr-clock-peak">
        {chart.peak_label}
      </text>
      <text x="130" y="146" textAnchor="middle" className="yr-clock-cap">
        {t("Peak hour")}
      </text>
    </svg>
  );
}

export function HourClock({ chart }: { chart: HourChart }) {
  return (
    <ChartCard id="clock" size="m" title={t("Hour of day")} figure={chart.key} note={chart.note} colour="var(--c-coral)" foot={chart.foot}>
      <div className="yr-clock-row">
        <Clock chart={chart} />
        <div className="yr-parts">
          {chart.parts.map((p) => (
            <div key={p.label} data-top={p.fraction > 0 && p.fraction === Math.max(...chart.parts.map((q) => q.fraction))}>
              <div>
                <span>{p.label}</span>
                <span className="yr-mono">{p.share_label}</span>
              </div>
              <span className="yr-part-bar">
                <span style={{ width: `${(p.fraction * 100).toFixed(1)}%` }} />
              </span>
            </div>
          ))}
        </div>
      </div>
    </ChartCard>
  );
}
