import { useState } from "react";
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
import { t } from "../../i18n/t";

const TABS = ["overview", "sessions", "achievements", "details"] as const;

type PaneProps = { card: GameCardView; tab: string; mutations: ReturnType<typeof useCardMutations>; onAddCloud: () => void; cloudSignal: number };

function Pane({ card, tab, mutations, onAddCloud, cloudSignal }: PaneProps) {
  if (tab === "sessions" && card.sessions) return <SessionsTab appid={card.header.appid} sessions={card.sessions} mutations={mutations} />;
  if (tab === "achievements" && card.achievements) return <AchievementsPane tab={card.achievements} />;
  if (tab === "details") {
    const hidden = card.actions.hidden || card.actions.hide_reason !== null;
    return <DetailsTab appid={card.appid} name={card.header.name} details={card.details} hidden={hidden} wishlist={card.actions.is_wishlist} mutations={mutations} onAddCloud={onAddCloud} cloudSignal={cloudSignal} />;
  }
  return <OverviewTab name={card.header.name} overview={card.overview} mutations={mutations} price={card.price} />;
}

function CardBody({ card, change, onClose }: { card: GameCardView; change: Parameters<typeof useCardMutations>[1]; onClose: () => void }) {
  const [picked, setPicked] = useState(() => (import.meta.env.DEV ? new URLSearchParams(location.search).get("tab") : null) ?? "overview");
  const [cloudSignal, setCloudSignal] = useState(0);
  const mutations = useCardMutations(card, change);
  const tabs = card.tabs.filter((tb) => (TABS as ReadonlyArray<string>).includes(tb.key));
  const tab = tabs.some((tb) => tb.key === picked) ? picked : "overview";
  const { tv } = useDisplay();
  const addCloud = () => {
    setPicked("details");
    setCloudSignal((n) => n + 1);
  };
  const { header, actions } = card;
  const bar = <CardActionBar header={header} actions={actions} mutations={mutations} onAddCloud={addCloud} />;
  const strip = <CardAlerts alerts={card.alerts} hideReason={actions.hide_reason} mutations={mutations} />;
  const decisions = <NeedsDecision appid={card.appid} />;
  const tabBar = <Tabs variant="sheet" label={t("Game sections")} value={tab} onChange={setPicked} items={tabs.map((tb) => ({ id: tb.key, label: tb.label }))} />;
  const pane = <Pane card={card} tab={tab} mutations={mutations} onAddCloud={addCloud} cloudSignal={cloudSignal} />;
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
      {decisions}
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
