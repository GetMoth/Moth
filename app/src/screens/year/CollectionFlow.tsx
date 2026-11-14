import type { CollectionEra } from "../../bindings/CollectionEra";
import type { CollectionFlow } from "../../bindings/CollectionFlow";
import { Art } from "./Art";
import { ChartCard } from "./ChartCard";
import { useChartStop, useScrollRegion } from "./chartFocus";
import { Legend } from "./parts";
import { t } from "../../i18n/t";

const UP = 150;

export function Flow({ chart }: { chart: CollectionFlow }) {
  const stop = useChartStop();
  const region = useScrollRegion(t("Coming in, going out, scrolls sideways"));
  const down = Math.max(0, ...chart.months.map((m) => m.finished_fraction)) * UP + 24;
  return (
    <ChartCard id="c_flow" size="m" title={t("Coming in, going out")} figure={chart.key} note={chart.note} colour="var(--c-pink)" foot={chart.caption}>
      <div className="yr-flow" {...region} style={{ "--up": `${UP}px`, "--down": `${down}px`, "--up-g": UP + 20, "--down-g": down } as React.CSSProperties}>
        {chart.months.map((m, i) => (
          <div key={m.label} className="yr-flow-col" title={m.tip} {...stop("flow", i, { value: t("{} added, {} finished", m.added, m.finished), label: m.label })}>
            <span className="yr-flow-up">
              <span className="yr-mono">{m.added || ""}</span>
              <span className="yr-flow-bar" data-kind="older" style={{ "--f": m.older_fraction } as React.CSSProperties} />
              <span className="yr-flow-bar" data-kind="new" style={{ "--f": m.new_fraction } as React.CSSProperties} />
            </span>
            <span className="yr-flow-down">
              <span className="yr-flow-bar" data-kind="done" style={{ "--f": m.finished_fraction } as React.CSSProperties} />
              <span className="yr-mono">{m.finished || ""}</span>
            </span>
            <span className="yr-flow-label yr-mono">{m.label}</span>
          </div>
        ))}
      </div>
      <div className="pn-extra">
        <Legend
          items={[
            { key: "new", label: chart.new_label, color: "var(--c-pink-light)" },
            { key: "older", label: chart.older_label, color: "var(--c-violet-deep)" },
            { key: "done", label: t("Finished"), color: "var(--c-teal)" },
          ]}
        />
      </div>
    </ChartCard>
  );
}

export function Era({ chart, onOpen }: { chart: CollectionEra; onOpen: (appid: string) => void }) {
  const stop = useChartStop();
  return (
    <ChartCard id="c_who2" size="m" title={t("What you added, what you played")} figure={chart.key} note={chart.note} colour="var(--c-violet)" foot={chart.caption}>
      <div className="yr-era">
        {chart.columns.map((c, i) => (
          <div key={c.label} className="yr-era-col" data-new={c.new_release} title={c.tip} {...stop("era", i, { value: c.hours_label, label: c.label })}>
            <span className="yr-era-dots" aria-hidden="true">
              {Array.from({ length: c.dots }, (_, i) => (
                <i key={i} />
              ))}
            </span>
            <span className="yr-era-bar-wrap">
              <span className="yr-era-bar" style={{ "--f": c.fraction } as React.CSSProperties} />
              <span className="yr-mono">{c.hours_label}</span>
            </span>
            <span className="yr-era-label yr-mono">{c.label}</span>
            {c.cover ? <Art appid={c.cover.appid} name={c.cover.name} onOpen={() => onOpen(c.cover!.appid)} /> : <span className="yr-art yr-art-gap" />}
          </div>
        ))}
      </div>
      <div className="pn-extra">
        <Legend
          items={[
            { key: "added", label: chart.added_legend ?? t("One game added this year"), color: "var(--c-pink)" },
            { key: "hours", label: chart.hours_legend ?? t("Hours played this year"), color: "var(--c-violet-deep)" },
          ]}
        />
      </div>
    </ChartCard>
  );
}
