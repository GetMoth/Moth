import type { MonthsChart as Months } from "../../bindings/MonthsChart";
import "../../styles/year-overview-time.css";
import { ChartCard } from "./ChartCard";
import { useChartStop } from "./chartFocus";
import { t } from "../../i18n/t";
import { ThemeFx } from "../../fx/PackEffect";
import { useLayoutEffect, useRef, useState } from "react";

function useLabelsCrowded(key: string) {
  const ref = useRef<HTMLDivElement>(null);
  const [crowded, setCrowded] = useState(false);
  useLayoutEffect(() => {
    const row = ref.current;
    if (!row) return;
    const measure = () => {
      const cells = Array.from(row.children) as HTMLElement[];
      if (row.clientWidth === 0 || cells.length === 0) return;
      const column = row.clientWidth / cells.length - 2;
      setCrowded(cells.some((el) => el.scrollWidth > column));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(measure);
    watch.observe(row);
    return () => watch.disconnect();
  }, [key]);
  return [ref, crowded] as const;
}

export function MonthsChart({ chart }: { chart: Months }) {
  const stop = useChartStop();
  const [labels, crowded] = useLabelsCrowded(chart.bars.map((b) => b.label).join());
  return (
    <ChartCard id="months" size="m" title={t("Hours by month")} figure={chart.key} note={chart.note} foot={chart.foot}>
      <div className="yr-bars" data-dense={chart.bars.length > 12 ? "true" : undefined} style={{ gridTemplateColumns: `repeat(${chart.bars.length}, minmax(0, 1fr))` }}>
        {chart.bars.map((b, i) => (
          <div key={b.label} className="yr-bar-col" title={b.tip} {...stop("months", i, { value: b.hours_label, label: b.label })}>
            <span className="yr-bar" data-tone={b.tone} style={{ height: `${(b.fraction * 100).toFixed(1)}%` }}>
              <span>{b.hours_label}</span>
              {b.tone === "biggest" && <ThemeFx slot="mark" n={6} size={1.1} pad={20} />}
            </span>
            {b.last_year !== null && <span className="yr-bar-last" style={{ bottom: `${(b.last_year * 100).toFixed(1)}%` }} />}
          </div>
        ))}
      </div>
      <div ref={labels} className="yr-bar-labels" data-dense={chart.bars.length > 12 ? "true" : undefined} data-crowded={crowded ? "true" : undefined} style={{ gridTemplateColumns: `repeat(${chart.bars.length}, minmax(0, 1fr))` }}>
        {chart.bars.map((b) => (
          <span key={b.label}>{b.label}</span>
        ))}
      </div>
    </ChartCard>
  );
}
