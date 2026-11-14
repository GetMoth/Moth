import type { CSSProperties } from "react";
import type { WeekChart } from "../../bindings/WeekChart";
import "../../styles/year-overview-time.css";
import { ChartCard } from "./ChartCard";
import { fromTip, useChartStop } from "./chartFocus";
import { t } from "../../i18n/t";

export function WeekBars({ chart }: { chart: WeekChart }) {
  const stop = useChartStop();
  return (
    <ChartCard id="week" size="m" title={t("Your week")} figure={chart.key} note={chart.note} foot={chart.foot}>
      <div className="yr-wk">
        {chart.circles.map((c, i) => (
          <div key={c.label} title={c.tip} data-weekend={c.weekend} data-best={c.best} {...stop("week", i, { value: c.hours_label, label: fromTip(c.tip).label })}>
            <span className="yr-wk-slot">
              <span className="yr-wk-bar" style={{ "--f": c.fraction } as CSSProperties} />
            </span>
            <span>{c.label}</span>
            <span className="yr-mono">{c.hours_label}</span>
          </div>
        ))}
      </div>
      <div className="yr-legend pn-extra">
        <span>
          <span className="yr-dot" aria-hidden="true" />
          {t("Weekdays")}
        </span>
        <span>
          <span className="yr-dot yr-dot-teal" aria-hidden="true" />
          {t("Weekend")}
        </span>
      </div>
    </ChartCard>
  );
}
