import { PanelCut } from "../../components/PanelParts";
import type { GamesHltb } from "../../bindings/GamesHltb";
import type { GamesSpans } from "../../bindings/GamesSpans";
import type { GamesTreemap } from "../../bindings/GamesTreemap";
import { coverImage, coverUrl } from "../../components/coverImage";
import { cx } from "../../components/cx";
import { ChartCard } from "./ChartCard";
import { Legend, Ticks } from "./parts";
import { pct, tone } from "./partsUtil";
import { t } from "../../i18n/t";

export function Treemap({ chart, onOpen }: { chart: GamesTreemap; onOpen: (appid: string) => void }) {
  return (
    <ChartCard id="g_tree" size="l" title={t("Hours by game")} figure={chart.key} note={chart.note} foot={chart.caption}>
      <div className="yr-tree" style={{ aspectRatio: String(chart.aspect) }}>
        {chart.tiles.map((tile) => (
          <button
            key={tile.game.appid}
            type="button"
            className="yr-tile"
            data-peak={tile.peak}
            title={`${tile.game.name} · ${tile.hours_label} · ${tile.share_label}`}
            style={{ insetInlineStart: pct(tile.x), top: pct(tile.y), width: pct(tile.w), height: pct(tile.h), backgroundImage: coverUrl(tile.game.appid) ? coverImage(tile.game.name, tile.game.appid) : "none", backgroundColor: coverUrl(tile.game.appid) ? undefined : "color-mix(in srgb, var(--c-text) 7%, transparent)", "--wash": (0.3 - tile.weight * 0.22).toFixed(2) } as React.CSSProperties}
            onClick={() => onOpen(tile.game.appid)}
          >
            <span className="yr-tile-name">{tile.game.name}</span>
            <span className="yr-tile-hours yr-mono">{tile.hours_label}</span>
          </button>
        ))}
      </div>
    </ChartCard>
  );
}

export function Spans({ chart, onOpen }: { chart: GamesSpans; onOpen: (appid: string) => void }) {
  return (
    <ChartCard id="g_spans" size="l" title={t("Timeline")} figure={chart.key} note={chart.note} foot={chart.caption}>
      <div className="yr-spans">
        {chart.rows.map((r) => (
          <div key={r.game.appid} className="yr-span" title={r.tip}>
            <button type="button" className="yr-span-name" onClick={() => onOpen(r.game.appid)}>
              {r.game.name}
            </button>
            <span className="yr-span-track">
              <span className={cx("yr-span-bar", r.lit && "lit")} data-status={r.status} style={{ insetInlineStart: pct(r.start), width: `max(6px, ${pct(r.end - r.start)})`, ...tone(r.color) }} />
            </span>
          </div>
        ))}
        <div className="yr-span yr-span-axisrow">
          <span />
          <span className="yr-span-track yr-span-axis">
            <Ticks ticks={chart.axis} />
          </span>
        </div>
      </div>
      <PanelCut />
      <div className="pn-extra">
        <Legend items={chart.legend} />
      </div>
    </ChartCard>
  );
}

export function Hltb({ chart, onOpen }: { chart: GamesHltb; onOpen: (appid: string) => void }) {
  const half = chart.band * 50;
  return (
    <ChartCard id="g_hltb" size="m" title={t("You vs HowLongToBeat")} figure={chart.key} note={chart.note} foot={chart.caption}>
      <div className="yr-hltb">
        {chart.rows.map((r) => (
          <div key={r.game.appid} className={cx("yr-hl", r.within && "within")} title={r.tip}>
            <div className="yr-hl-top">
              <button type="button" onClick={() => onOpen(r.game.appid)}>
                {r.game.name}
              </button>
              <span className="yr-hl-value yr-mono">{r.label}</span>
            </div>
            <div className="yr-hl-track">
              <span className="yr-hl-band" style={{ insetInlineStart: `${50 - half}%`, width: `${half * 2}%` }} />
              <span className={cx("yr-hl-bar", r.faster ? "faster" : "slower")} style={r.faster ? { insetInlineEnd: "50%", width: `${r.bar * 50}%` } : { insetInlineStart: "50%", width: `${r.bar * 50}%` }} />
              <span className="yr-hl-centre" />
            </div>
          </div>
        ))}
      </div>
      <PanelCut />
    </ChartCard>
  );
}
