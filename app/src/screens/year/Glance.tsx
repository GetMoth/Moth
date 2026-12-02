import type { CSSProperties } from "react";
import type { GlanceCard } from "../../bindings/GlanceCard";
import type { ShelfBalance } from "../../bindings/ShelfBalance";
import { brandColor } from "../../brand/brands";
import { BrandLogo } from "../../components/BrandLogo";
import { coverImage } from "../../components/coverImage";
import { Icon } from "../../components/Icon";
import { usePanel } from "../../components/panelContext";
import { PanelGrip, PanelHead, PanelTitle } from "../../components/PanelParts";
import "../../styles/year-overview-time.css";
import { yearTabOf, type YearTabId } from "./yearTabs";
import { t } from "../../i18n/t";

const toneOf = (card: GlanceCard) => (card.key === "finishing" ? "var(--c-teal)" : "var(--c-violet)");

function Card({ card, onTab }: { card: GlanceCard; onTab: (tab: YearTabId) => void }) {
  const tone = toneOf(card);
  return (
    <button type="button" className="yr-glance-card" data-key={card.key} style={{ "--tone": tone } as CSSProperties} onClick={() => onTab(yearTabOf(card.tab))}>
      <span className="yr-glance-k">
        {card.device && <BrandLogo id={card.device} size={14} color={brandColor(card.device)} />}
        {card.kicker}
      </span>
      <span className="yr-glance-row">
        <span className="yr-glance-big">{card.big}</span>
        {card.cover && <span className="yr-glance-cover" aria-hidden="true" style={{ backgroundImage: coverImage(card.cover.name, card.cover.appid) }} />}
      </span>
      <span className="yr-glance-line">{card.line}</span>
      <span className="yr-glance-cta pn-extra">
        {card.cta}
        <Icon name="arrow-right" />
      </span>
    </button>
  );
}

export function AtAGlance({ cards, onTab }: { cards: GlanceCard[]; onTab: (tab: YearTabId) => void }) {
  const panel = usePanel("ov_glance", "l");
  if (!cards.length) return null;
  return (
    <section className="yr-glance pn" aria-labelledby="yr-glance-h" {...panel?.props}>
      <div className="yr-glance-head">
        <PanelGrip panel={panel} title={t("Summary")} />
        <PanelTitle panel={panel} title={t("Summary")} id="yr-glance-h" />
      </div>
      <p className="pn-summary">{cards.map((c) => `${c.kicker} ${c.big}`).join(" · ")}</p>
      <div className="yr-glance-grid pn-more">
        {cards.map((c) => (
          <Card key={c.key} card={c} onTab={onTab} />
        ))}
      </div>
    </section>
  );
}

function Bar({ label, fraction, count, tone }: { label: string; fraction: number; count: number; tone: "started" | "finished" }) {
  return (
    <>
      <span>{label}</span>
      <span className="yr-bal-bar">
        <span data-tone={tone} style={{ width: `${(fraction * 100).toFixed(0)}%` }} />
      </span>
      <span className="yr-bal-n">{count}</span>
    </>
  );
}

export function ShelfBalanceSection({ balance }: { balance: ShelfBalance | null }) {
  const panel = usePanel("ov_bal", "l");
  if (!balance) return null;
  return (
    <section className="yr-bal pn" aria-label={t("Started vs finished")} {...panel?.props}>
      {panel && <PanelHead panel={panel} title={t("Started vs finished")} />}
      <div className="yr-bal-net">
        <span data-sign={balance.net >= 0 ? "up" : "down"}>{balance.net_label}</span>
        <span>{t("started vs finished")}</span>
      </div>
      <div className="yr-bal-body">
        <span className="yr-bal-line">{balance.line}</span>
        <div className="yr-bal-bars pn-more">
          <Bar label={t("Started new")} fraction={balance.started_fraction} count={balance.started} tone="started" />
          <Bar label={t("Finished")} fraction={balance.finished_fraction} count={balance.finished} tone="finished" />
        </div>
      </div>
    </section>
  );
}
