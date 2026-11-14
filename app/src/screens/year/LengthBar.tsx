import type { LengthChart } from "../../bindings/LengthChart";
import "../../styles/year-overview-time.css";
import { ChartCard } from "./ChartCard";
import { useChartStop } from "./chartFocus";
import { t } from "../../i18n/t";


export function LengthBar({ chart }: { chart: LengthChart }) {
  const stop = useChartStop();
  return (
    <ChartCard id="lens" size="m" title={t("How long you play")} figure={chart.key} note={chart.note} foot={chart.foot}>
      <div className="yr-len" role="img" aria-label={chart.buckets.map((b) => `${b.label} ${b.share_label}`).join(", ")}>
        {chart.buckets.map((b, i) => (
          <span key={b.label} data-step={i} data-common={b.most_common} title={`${b.label} · ${b.count}`} style={{ flex: `${Math.max(0.02, b.share).toFixed(3)} 1 0` }} {...stop("lengths", i, { value: b.legend, label: b.label })}>
            {b.share >= 0.08 ? b.share_label : ""}
          </span>
        ))}
      </div>
      <div className="yr-len-legend">
        {chart.buckets.map((b, i) => (
          <div key={b.label} data-common={b.most_common}>
            <span data-step={i} aria-hidden="true" />
            <span>
              <span>{b.label}</span>
              <span className="yr-mono">{b.legend}</span>
            </span>
          </div>
        ))}
      </div>
    </ChartCard>
  );
}
