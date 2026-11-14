import type { TasteBacklog } from "../../bindings/TasteBacklog";
import type { TasteGenres } from "../../bindings/TasteGenres";
import type { TasteHero } from "../../bindings/TasteHero";
import { Art } from "./Art";
import { ChartCard } from "./ChartCard";
import { useChartStop } from "./chartFocus";
import { usePanel } from "../../components/panelContext";
import { PanelHead } from "../../components/PanelParts";
import { Swatch } from "./parts";
import { tone } from "./partsUtil";
import { t } from "../../i18n/t";

export function Hero({ hero, onOpen }: { hero: TasteHero; onOpen: (appid: string) => void }) {
  const panel = usePanel("t_taste", "l");
  return (
    <section aria-label={t("Your taste")} className="yr-section pn" {...panel?.props}>
      <PanelHead panel={panel} title={t("Your taste")} level={3} />
      <div className="yr-taste-hero" aria-label={hero.kicker}>
        <div className="yr-taste-text">
          <span className="yr-taste-kicker pn-more">{hero.kicker}</span>
          <p className="yr-taste-sentence">{hero.sentence}</p>
          <div className="yr-tags pn-more">
            {hero.tags.map((tag) => (
              <span key={tag.label} className="yr-tag" style={tone(tag.color)}>
                {tag.label}
              </span>
            ))}
          </div>
        </div>
        <div className="yr-taste-fan pn-more">
          {hero.fan.map((f) => (
            <span key={f.slot} data-slot={f.slot}>
              <Art appid={f.game.appid} name={f.game.name} onOpen={() => onOpen(f.game.appid)} />
            </span>
          ))}
        </div>
      </div>
    </section>
  );
}

export function Genres({ chart, onOpen }: { chart: TasteGenres; onOpen: (appid: string) => void }) {
  const stop = useChartStop();
  return (
    <ChartCard id="t_gen" size="m" title={t("Genre mix")} figure={chart.key} note={chart.note} foot={chart.caption}>
      <div className="yr-genres">
        {chart.tiles.map((tile, i) => (
          <div key={tile.genre} className="yr-genre" {...stop("genres", i, { value: `${tile.share_label}, ${tile.hours_label}`, label: tile.genre })} data-top={tile.top} data-lead={tile.lead} style={{ ...tone(tile.color), flexGrow: tile.share * 100 }} title={`${tile.genre} · ${tile.hours_label}`}>
            <span className="yr-genre-share">{tile.share_label}</span>
            <span className="yr-genre-name">{tile.genre}</span>
            <span className="yr-genre-hours yr-mono">{tile.hours_label}</span>
            <span className="yr-genre-covers pn-extra">
              {tile.games.slice(0, 4).map((g) => (
                <Art key={g.appid} appid={g.appid} name={g.name} onOpen={() => onOpen(g.appid)} />
              ))}
            </span>
          </div>
        ))}
      </div>
    </ChartCard>
  );
}

export function Backlog({ backlog, onOpen }: { backlog: TasteBacklog; onOpen: (appid: string) => void }) {
  const panel = usePanel("t_backlog", "l");
  const best = backlog.cards[0];
  return (
    <section aria-label={t("Waiting in your backlog")} className="yr-section pn" {...panel?.props}>
      <PanelHead panel={panel} title={t("Waiting in your backlog")} level={3} />
      {best && (
        <p className="pn-summary">
          {best.game.name}, {best.match_label}
        </p>
      )}
      <p className="yr-lead pn-more pn-extra">{backlog.lead}</p>
      <div className="yr-backlog-box pn-more">
        <div className="yr-backlog">
          {backlog.cards.map((c) => (
            <div key={c.game.appid} className="yr-wish">
              <span className="yr-wish-art">
                <Art appid={c.game.appid} name={c.game.name} onOpen={() => onOpen(c.game.appid)} />
                <span className="yr-match">{c.match_label}</span>
              </span>
              <span className="yr-wish-name">{c.game.name}</span>
              <span className="yr-wish-why">
                <Swatch color={c.why_color} />
                {c.why}
              </span>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
