import { usePanel } from "../../components/panelContext";
import { PanelHead, PanelCut } from "../../components/PanelParts";
import type { CollectionLengths } from "../../bindings/CollectionLengths";
import type { CollectionPeople } from "../../bindings/CollectionPeople";
import type { CollectionShelf } from "../../bindings/CollectionShelf";
import type { CollectionSummary } from "../../bindings/CollectionSummary";
import { Art } from "./Art";
import { ChartCard } from "./ChartCard";
import { Legend, Ticks } from "./parts";
import { pct, tone } from "./partsUtil";
import { themed } from "../../components/themed";
import { t } from "../../i18n/t";

export function Summary({ summary }: { summary: CollectionSummary }) {
  const panel = usePanel("c_col", "l");
  return (
    <section aria-label={t("Your collection")} className="yr-section pn" {...panel?.props}>
      <PanelHead panel={panel} title={t("Your collection")} level={3} />
      <div className="yr-sum">
        <span className="yr-sum-kicker pn-more">{summary.kicker}</span>
        <p className="yr-sum-lead">{summary.lead}</p>
        <div className="yr-sum-stats pn-more">
          {summary.stats.map((s) => (
            <div key={s.label}>
              <span className="yr-sum-value yr-mono" style={{ color: themed(s.color) }}>
                {s.value}
              </span>
              <span>{s.label}</span>
            </div>
          ))}
        </div>
        <p className="yr-foot yr-sum-limits pn-extra">{summary.limits}</p>
      </div>
    </section>
  );
}

export function Shelf({ chart, onOpen }: { chart: CollectionShelf; onOpen: (appid: string) => void }) {
  return (
    <ChartCard id="c_shelf" size="l" title={t("From shelf to screen")} figure={chart.key} note={chart.note} colour="var(--c-violet)">
      <div className="yr-shelf">
        {chart.rows.map((r) => (
          <div key={r.game.appid} className="yr-wait">
            <span className="yr-wait-game">
              <Art appid={r.game.appid} name={r.game.name} onOpen={() => onOpen(r.game.appid)} />
              <span>
                <span>{r.game.name}</span>
                <span>{r.release_label}</span>
              </span>
            </span>
            <span className="yr-wait-track">
              <span className="yr-wait-line" style={{ insetInlineStart: pct(r.added), width: pct(r.until - r.added) }} />
              <span className="yr-wait-dot" data-kind="added" style={{ insetInlineStart: pct(r.added) }} />
              <span className="yr-wait-dot" data-kind={r.played === null ? "open" : "played"} style={{ insetInlineStart: pct(r.played ?? r.until) }} />
            </span>
            <span className="yr-wait-label">{r.label}</span>
          </div>
        ))}
        <div className="yr-wait yr-wait-axis">
          <span />
          <span className="yr-wait-track">
            <Ticks ticks={chart.axis} />
          </span>
          <span />
        </div>
      </div>
      <PanelCut />
      <div className="pn-extra">
        <Legend
          items={[
            { key: "added", label: t("Added"), color: "var(--c-pink)" },
            { key: "played", label: t("First played"), color: "var(--c-violet)" },
            { key: "open", label: t("Not started yet"), color: "transparent" },
          ]}
        />
      </div>
    </ChartCard>
  );
}

export function People({ chart, onOpen }: { chart: CollectionPeople; onOpen: (appid: string) => void }) {
  return (
    <ChartCard id="c_who" size="m" title={t("New faces and old friends")} figure={chart.key} note={chart.note} colour="var(--c-teal)" foot={chart.caption}>
      <div className="yr-people-chart">
        <div className="yr-people-bar" aria-hidden="true">
          {chart.groups.map((g) => (
            <span key={g.key} style={{ flex: `${g.share} 1 0`, background: themed(g.color) }} />
          ))}
        </div>
        <div className="yr-people">
        {chart.groups.map((g) => (
          <div key={g.key} style={tone(g.color)}>
            <span className="yr-people-share">{g.share_label}</span>
            <span className="yr-people-label">{g.label}</span>
            <span className="yr-people-sub">{g.sub}</span>
            <span className="yr-mono yr-people-hours">{g.hours_label}</span>
            <span className="yr-people-covers pn-extra">
              {g.games.slice(0, 6).map((c) => (
                <Art key={c.appid} appid={c.appid} name={c.name} onOpen={() => onOpen(c.appid)} />
              ))}
            </span>
          </div>
        ))}
        </div>
      </div>
    </ChartCard>
  );
}

const R = 36;
const CIRC = 2 * Math.PI * R;

export function Lengths({ chart }: { chart: CollectionLengths }) {
  return (
    <ChartCard id="c_len" size="m" title={t("Short games, long games")} figure={chart.key} note={chart.note} colour="var(--c-teal)" foot={chart.caption}>
      <div className="yr-lengths">
        {chart.groups.map((g) => (
          <div key={g.key} className="yr-gauge">
            <svg viewBox="0 0 88 88" role="img" aria-label={t("{}: {}", g.label, g.line)}>
              <circle cx="44" cy="44" r={R} className="yr-gauge-bg" />
              <circle cx="44" cy="44" r={R} className="yr-gauge-arc" style={{ stroke: themed(g.color) }} strokeDasharray={`${(g.rate * CIRC).toFixed(1)} ${CIRC.toFixed(1)}`} transform="rotate(-90 44 44)" />
              <text x="44" y="49" textAnchor="middle">
                {g.rate_label}
              </text>
            </svg>
            <span>
              <span className="yr-gauge-label">{g.label}</span>
              <span>{g.sub}</span>
              <span className="pn-extra">{g.line}</span>
            </span>
          </div>
        ))}
      </div>
    </ChartCard>
  );
}
