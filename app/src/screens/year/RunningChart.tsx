import type { RunningChart as Running } from "../../bindings/RunningChart";
import "../../styles/year-overview-time.css";
import { ChartCard } from "./ChartCard";
import { areaPath, linePath } from "./geometry";
import { t } from "../../i18n/t";

export function RunningChart({ chart }: { chart: Running }) {
  return (
    <ChartCard id="running" size="m" title={t("Running total")} figure={chart.key} note={chart.note} foot={chart.foot}>
      <div className="yr-legend pn-extra">
        <span>
          <span className="yr-swatch-line" aria-hidden="true" />
          {chart.this_name ?? t("This year")}{" · "}<span className="yr-mono">{chart.this_label}</span>
        </span>
        {chart.last_year && chart.last_label && (
          <span>
            <span className="yr-swatch-dash" aria-hidden="true" />
            {t("Last year by now")}{" · "}<span className="yr-mono">{chart.last_label}</span>
          </span>
        )}
      </div>
      <svg className="yr-run" viewBox="0 0 600 200" preserveAspectRatio="none" role="img" aria-label={chart.note}>
        <defs>
          <linearGradient id="yr-run-fill" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" style={{ stopColor: "var(--k-c3aeff, #c3aeff)", stopOpacity: 0.45 }} />
            <stop offset="1" style={{ stopColor: "var(--k-8f6bff, #8f6bff)", stopOpacity: 0 }} />
          </linearGradient>
        </defs>
        {chart.last_year && <path className="yr-run-last" d={linePath(chart.last_year)} vectorEffect="non-scaling-stroke" />}
        <path d={areaPath(chart.points)} fill="url(#yr-run-fill)" />
        <path className="yr-run-line" d={linePath(chart.points)} vectorEffect="non-scaling-stroke" />
      </svg>
      <div className="yr-axis">
        {chart.axis.map((tick, i) => (
          <span key={`${tick.label}@${tick.x}`} hidden={chart.axis.length > 12 && i % 3 !== 0} style={{ insetInlineStart: `${(tick.x * 100).toFixed(1)}%` }}>
            {tick.label}
          </span>
        ))}
      </div>
    </ChartCard>
  );
}
