import { useId, useState } from "react";
import type { PlatformsDevices } from "../../bindings/PlatformsDevices";
import type { PlatformsGames } from "../../bindings/PlatformsGames";
import type { PlatformsLibrary } from "../../bindings/PlatformsLibrary";
import type { PlatformsStores } from "../../bindings/PlatformsStores";
import { brandColor, brandIdOf, brandThemed } from "../../brand/brands";
import { BrandLogo } from "../../components/BrandLogo";
import { Art } from "./Art";
import { ChartCard } from "./ChartCard";
import { useChartStop } from "./chartFocus";
import { Button } from "../../components/Button";
import { cx } from "../../components/cx";
import { Legend } from "./parts";
import { pct, tone } from "./partsUtil";
import { themed } from "../../components/themed";
import { t } from "../../i18n/t";

const colorOf = (name: string, fallback: string): string => (brandIdOf(name) ? brandColor(name) : themed(fallback));
const toneOf = (name: string, fallback: string): string => (brandIdOf(name) ? brandThemed(name) : themed(fallback));

function StoreTile({ card: c, index: i, onOpen }: { card: PlatformsStores["cards"][number]; index: number; onOpen: (appid: string) => void }) {
  const stop = useChartStop();
  const [asked, setAsked] = useState(false);
  const hint = useId();
  return (
    <div className="yr-store" data-top={c.top} style={tone(toneOf(c.name, c.color))} {...stop("stores", i, { value: c.hours_label, label: `${c.name}, ${c.share_label}` })}>
      <header>
        <span className="yr-store-name">
          <BrandLogo id={c.name} size={18} tile={30} tint={15} color={colorOf(c.name, c.color)} />
          <span>{c.name}</span>
          {c.hint && <Button variant="ghost" size="xs" iconOnly icon="info" className="yr-store-i" aria-expanded={asked} aria-controls={hint} aria-label={t("About {}", c.name)} title={t("About {}", c.name)} onClick={() => setAsked(!asked)} />}
        </span>
        <span className="yr-mono">{c.share_label}</span>
      </header>
      <span className="yr-store-hours yr-mono">{c.hours_label}</span>
      {c.before_label && <span className="yr-store-before yr-mono">{c.before_label}</span>}
      {c.hint && (
        <span id={hint} className="yr-store-hint" data-shown={asked || undefined}>
          {c.hint}
        </span>
      )}
      <div className="yr-store-stats">
        <span>
          <b className="yr-mono">{c.sessions}</b>{c.sessions_word}
        </span>
        <span>
          <b className="yr-mono">{c.games}</b>{c.games_word}
        </span>
        <span>
          <b className="yr-mono">{c.sitting_label}</b>{t("a session")}
        </span>
      </div>
      <div className="yr-store-covers pn-extra">
        {c.covers.slice(0, 5).map((g) => (
          <Art key={g.appid} appid={g.appid} name={g.name} onOpen={() => onOpen(g.appid)} />
        ))}
      </div>
    </div>
  );
}

export function Stores({ chart, onOpen }: { chart: PlatformsStores; onOpen: (appid: string) => void }) {
  return (
    <ChartCard id="p_st" size="l" title={t("Stores")} figure={chart.key} note={chart.note} foot={chart.caption}>
      <div className="yr-fill">
        <div className="yr-people-bar" aria-hidden="true">
          {chart.cards.map((c) => (
            <span key={c.name} style={{ flex: `${c.share} 1 0`, background: colorOf(c.name, c.color) }} />
          ))}
        </div>
        <div className="yr-stores">
          {chart.cards.map((c, i) => (
            <StoreTile key={c.name} card={c} index={i} onOpen={onOpen} />
          ))}
        </div>
      </div>
    </ChartCard>
  );
}

export function Devices({ chart }: { chart: PlatformsDevices }) {
  const stop = useChartStop();
  return (
    <ChartCard id="p_dev" size="m" title={chart.title} figure={chart.key} note={chart.note} foot={chart.caption}>
      <div className="yr-devices">
        {chart.rows.map((d, i) => (
          <div key={d.name} className="yr-device" data-top={d.top} style={tone(toneOf(d.name, d.color))} {...stop("devices", i, { value: d.hours_label, label: d.name }, { axis: "y" })}>
            <BrandLogo id={d.name} size={18} tile={30} tint={15} color={colorOf(d.name, d.color)} />
            <span className="yr-device-main">
              <span className="yr-device-top">
                <span>{d.name}</span>
                <span>{d.line}</span>
              </span>
              <span className="yr-hbar">
                <span style={{ width: pct(d.fraction) }} />
              </span>
              <span className="yr-device-sub pn-extra">{d.sessions_label}</span>
            </span>
            <span className="yr-device-sit">
              <b className="yr-mono">{d.sitting_label}</b>{t("a session")}
            </span>
          </div>
        ))}
      </div>
    </ChartCard>
  );
}

export function Library({ chart }: { chart: PlatformsLibrary }) {
  const stop = useChartStop();
  return (
    <ChartCard id="p_lib" size="m" title={t("Library by store")} figure={chart.key} note={chart.note} foot={chart.caption}>
      <div className="yr-fill">
        <Legend items={chart.legend} />
        <div className="yr-lib">
          {chart.rows.map((r, i) => (
            <div key={r.name} className="yr-lib-row" {...stop("library", i, { value: `${r.owned_label}, ${r.opened_label}`, label: r.name }, { axis: "y" })}>
              <span className="yr-lib-name">{r.name}</span>
              <span className="yr-seg" role="img" aria-label={r.segments.filter((s) => s.count).map((s) => `${s.count} ${s.status}`).join(", ")}>
                {r.segments.filter((s) => s.count > 0).map((s) => (
                  <span key={s.status} style={{ flex: `${s.fraction} 1 0`, background: themed(s.color) }} />
                ))}
              </span>
              <span className="yr-lib-cell">{r.owned_label}</span>
              <span className="yr-lib-cell">{r.opened_label}</span>
              <span className="yr-lib-rate">
                <b className="yr-mono">{r.rate_label}</b>{t("finish rate")}
              </span>
            </div>
          ))}
        </div>
      </div>
    </ChartCard>
  );
}

export function StatusGames({ chart, onOpen }: { chart: PlatformsGames; onOpen: (appid: string) => void }) {
  return (
    <ChartCard id="p_grp" size="l" title={chart.kicker} figure={chart.key} note={chart.note} foot={chart.caption}>
      <div className="yr-status">
        {chart.groups.map((g) => (
          <div key={g.status.key} className={cx("yr-status-group", g.lit && "lit")} style={{ ...tone(g.status.color), flexGrow: Math.max(1, g.games.length) }}>
            <span className="yr-status-head">
              <i aria-hidden="true" />
              {g.status.label}
              <span className="yr-mono">{g.status.count}</span>
            </span>
            <div className="yr-status-covers">
              {g.games.map((x) => (
                <Art key={x.game.appid} appid={x.game.appid} name={x.game.name} className={g.lit ? "lit" : undefined} onOpen={() => onOpen(x.game.appid)} />
              ))}
            </div>
          </div>
        ))}
      </div>
    </ChartCard>
  );
}
