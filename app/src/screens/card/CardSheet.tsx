import { useEffect, useState } from "react";
import { useApi } from "../../api";
import { AchievementsSection } from "./AchievementsSection";
import { PlanSection } from "./PlanSection";
import { Button } from "../../components/Button";
import { SideSheet } from "../../components/SideSheet";
import { Tabs } from "../../components/Tabs";
import { useDisplay } from "../../shell/display";
import "../../styles/card.css";
import { CardActionBar } from "./CardActionBar";
import { AchievementsPane } from "./AchievementsPane";
import { CardAlerts } from "./CardAlerts";
import { NeedsDecision } from "../settings/NeedsDecision";
import { CardHeader } from "./CardHeader";
import { DetailsTab } from "./DetailsTab";
import { OverviewTab } from "./OverviewTab";
import { SessionsTab } from "./SessionsTab";
import { StatusControl } from "./StatusControl";
import { TvCard } from "./TvCard";
import { useCardMutations } from "./useCardMutations";
import { useGameCard } from "./useGameCard";
import type { GameCardView } from "../../bindings/GameCardView";
import { t, tp } from "../../i18n/t";

const TABS = ["overview", "plan", "sessions", "achievements", "details"] as const;

/** How many "Needs your decision" rows are about this game: the Sessions tab carries the count. */
function useDecisionCount(appid: string): number {
  const api = useApi();
  const [n, setN] = useState(0);
  useEffect(() => {
    let live = true;
    api.getSessionTwins().then((v) => live && setN(v.rows.filter((r) => r.covers.length === 1 && r.covers[0] === appid).length), () => {});
    return () => {
      live = false;
    };
  }, [api, appid]);
  return n;
}

type PaneProps = { card: GameCardView; tab: string; mutations: ReturnType<typeof useCardMutations>; onAddCloud: () => void; cloudSignal: number; onTab: (tab: string) => void };

function Pane({ card, tab, mutations, onAddCloud, cloudSignal, onTab }: PaneProps) {
  const { tv } = useDisplay();
  if (tab === "plan" && card.overview.plan)
    return (
      <div className="cd-pane">
        <PlanSection plan={card.overview.plan} mutations={mutations} />
      </div>
    );
  if (tab === "sessions" && card.sessions)
    return (
      <div className="cd-pane">
        {!tv && <NeedsDecision appid={card.appid} />}
        <SessionsTab appid={card.header.appid} sessions={card.sessions} mutations={mutations} />
      </div>
    );
  if (tab === "achievements" && card.achievements)
    return (
      <div className="cd-pane">
        <AchievementsPane tab={card.achievements} />
        {!tv && card.overview.achievements && <AchievementsSection achievements={card.overview.achievements} name={card.header.name} seeAllOnly />}
      </div>
    );
  if (tab === "details") {
    const hidden = card.actions.hidden || card.actions.hide_reason !== null;
    return <DetailsTab appid={card.appid} name={card.header.name} details={card.details} hidden={hidden} wishlist={card.actions.is_wishlist} mutations={mutations} onAddCloud={onAddCloud} cloudSignal={cloudSignal} />;
  }
  return <OverviewTab name={card.header.name} overview={card.overview} mutations={mutations} price={card.price} onTab={onTab} />;
}

function CardBody({ card, change, onClose }: { card: GameCardView; change: Parameters<typeof useCardMutations>[1]; onClose: () => void }) {
  const [picked, setPicked] = useState(() => (import.meta.env.DEV ? new URLSearchParams(location.search).get("tab") : null) ?? "overview");
  const [cloudSignal, setCloudSignal] = useState(0);
  const mutations = useCardMutations(card, change);
  const decisionCount = useDecisionCount(card.appid);
  const { tv } = useDisplay();
  const withPlan = card.overview.plan && !tv ? [card.tabs[0]!, { key: "plan", label: t("Plan") }, ...card.tabs.slice(1)] : card.tabs;
  const tabs = withPlan
    .filter((tb) => (TABS as ReadonlyArray<string>).includes(tb.key))
    .map((tb) => (tb.key === "sessions" && decisionCount > 0 && !tv ? { ...tb, badge: decisionCount, ariaLabel: tp(decisionCount, "Sessions, {} needs your decision", "Sessions, {} need your decision") } : tb));
  const tab = tabs.some((tb) => tb.key === picked) ? picked : "overview";
  const addCloud = () => {
    setPicked("details");
    setCloudSignal((n) => n + 1);
  };
  const { header, actions } = card;
  const bar = <CardActionBar header={header} actions={actions} mutations={mutations} onAddCloud={addCloud} />;
  const strip = <CardAlerts alerts={card.alerts} hideReason={actions.hide_reason} mutations={mutations} />;
  const decisions = <NeedsDecision appid={card.appid} />;
  const tabBar = <Tabs variant="sheet" label={t("Game sections")} value={tab} onChange={setPicked} items={tabs.map((tb) => ({ id: tb.key, label: tb.label, badge: "badge" in tb ? tb.badge : undefined, ariaLabel: "ariaLabel" in tb ? tb.ariaLabel : undefined }))} />;
  const pane = <Pane card={card} tab={tab} mutations={mutations} onAddCloud={addCloud} cloudSignal={cloudSignal} onTab={setPicked} />;
  const status = <StatusControl name={header.name} status={header.status} statusLabel={header.status_label} live={header.live} actions={actions} mutations={mutations} />;
  if (tv) {
    return (
      <TvCard card={card} tabs={tabs} mutations={mutations} tab={tab} onTab={setPicked} onClose={onClose} status={status}>
        {bar}
        {strip}
        {tabBar}
        {pane}
        {decisions}
      </TvCard>
    );
  }
  return (
    <div className="cd-card">
      <CardHeader header={header} status={status} onClose={onClose} />
      {bar}
      {strip}
      {tabBar}
      {pane}
    </div>
  );
}

function CardPending({ error, onClose }: { error: string | null; onClose: () => void }) {
  return (
    <div className="cd-pending">
      <p className="cd-loading" role={error ? "alert" : "status"}>
        {error ? t("This game's card couldn't load. Close it and open it again.") : t("Loading…")}
      </p>
      <Button variant="secondary" onClick={onClose}>
        {t("Close")}
      </Button>
    </div>
  );
}

export function OpenSheet({ appid, onClose }: { appid: string; onClose: () => void }) {
  const { card, error, change } = useGameCard(appid);
  const { tv } = useDisplay();
  return (
    <SideSheet label={card?.header.name ?? t("Game")} onClose={onClose} full={tv}>
      {card ? <CardBody card={card} change={change} onClose={onClose} /> : <CardPending error={error} onClose={onClose} />}
    </SideSheet>
  );
}
