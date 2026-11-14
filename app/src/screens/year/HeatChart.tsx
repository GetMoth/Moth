import { useEffect, useRef, useState, type CSSProperties } from "react";
import type { HeatChart as Heat } from "../../bindings/HeatChart";
import "../../styles/year-overview-time.css";
import { ChartCard } from "./ChartCard";
import { fromTip, useChartStop, useScrollRegion } from "./chartFocus";
import { t } from "../../i18n/t";

const WIDE_FROM = 28;

export function HeatChart({ heat }: { heat: Heat }) {
  const stop = useChartStop();
  const region = useScrollRegion(t("Day by day, scrolls sideways"));
  const box = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(false);
  const weeks = heat.weeks.length;
  useEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const measure = () => setWide(el.clientWidth / Math.max(1, weeks) >= WIDE_FROM);
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => watch.disconnect();
  }, [weeks]);
  return (
    <ChartCard id="day" size="l" title={t("Day by day")} figure={heat.key} note={heat.note} foot={heat.caption}>
      <div className="yr-heat-scroll" {...region}>
        <div ref={box} className="yr-heat" data-bars={wide ? "wide" : "compact"} style={{ "--weeks": heat.weeks.length } as CSSProperties}>
          {heat.weeks.map((w, i) => (
            <div key={i} className="yr-heat-week">
              <span>{w.label}</span>
              {w.cells.map((c, j) => (
                <span key={j} title={c.tip || undefined} data-tier={c.tier} data-today={c.today} data-blank={c.blank} {...(c.blank ? {} : stop("heat", i * 7 + j, fromTip(c.tip), { col: i, row: j }))} />
              ))}
            </div>
          ))}
        </div>
      </div>
      <div className="yr-heat-legend pn-extra">
        <span>
          {heat.legend_min}
          {[0, 1, 2, 3, 4, 5].map((tier) => (
            <span key={tier} data-tier={tier} aria-hidden="true" />
          ))}
          {heat.legend_max}
        </span>
        <span>
          <span data-today="true" aria-hidden="true" />
          {t("Today")}
        </span>
      </div>
    </ChartCard>
  );
}
