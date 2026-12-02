import { NeedsLine } from "./NeedsLine";
import { PanelGrid } from "../../components/PanelGrid";
import { useEffect, useMemo } from "react";
import type { UpNextItem } from "../../bindings/UpNextItem";
import { pressedByPad } from "../../pad/useStops";
import { useDisplay } from "../../shell/display";
import { useFocusMemory } from "../../shell/focusMemory";
import { usePrompts } from "../../pad/usePrompts";
import { promptsFor } from "../../pad/prompts";
import { useFocusedStop } from "../../pad/useFocusedStop";
import { useCommands, useShell } from "../../shell/context";
import { useLayout } from "../../shell/layoutContext";
import { LiveStatusLine } from "../../shell/pages";
import "../../styles/tonight.css";
import { tonightCommands } from "./commands";
import { ElsewhereCard, NowCard } from "./NowCard";
import { useLiveLoad } from "../../shell/liveState";
import { OfflineBanner, PageHeader } from "./PageHeader";
import { PullSearch } from "./PullSearch";
import { Picks } from "./Picks";
import { Plan } from "./Plan";
import { QueueTimeline } from "./QueueTimeline";
import { TvQueueMenu } from "./TvQueueMenu";
import { useMoveMode } from "./useMoveMode";
import { useTonightPad } from "./useTonightPad";
import { Nights } from "./Nights";
import { Goals } from "./Goals";
import { Prices } from "./Prices";
import { Radar } from "./Radar";
import { radarEmpty } from "./radarEmpty";
import { UpNext } from "./UpNext";
import { useOnline } from "./useOnline";
import { useTonightActions } from "./useTonightActions";
import { LoadFailed } from "../../components/LoadFailed";
import { useTonightData } from "./useTonightData";
import { Week } from "./Week";
import { usePhone } from "../../shell/usePhonePlatform";
import { useNightsData } from "./useNightsData";
import { t } from "../../i18n/t";

function Unavailable({ message, onRetry }: { message: string | null; onRetry: () => void }) {
  return (
    <section className="m-page" aria-labelledby="tn-fallback-h">
      <h1 id="tn-fallback-h" className="t-page-h1">
        {t("Plan")}
      </h1>
      {message && <LoadFailed message={t("Plan couldn't load. {}", message)} onRetry={onRetry} />}
      <LiveStatusLine />
    </section>
  );
}

function Loading() {
  return (
    <section
      className="m-page"
      aria-busy="true"
      aria-labelledby="tn-fallback-h"
    >
      <h1 id="tn-fallback-h" className="t-page-h1">
        {t("Plan")}
      </h1>
      <div className="tn-skel" aria-hidden="true">
        <div className="tn-skel-hero" />
        <div className="tn-skel-row" />
        <div className="tn-skel-row" />
        <div className="tn-skel-row" />
      </div>
    </section>
  );
}

const NO_ITEMS: ReadonlyArray<UpNextItem> = [];

export function Tonight() {
  const data = useTonightData();
  const nights = useNightsData();
  const top = nights.view?.top ?? null;
  const shell = useShell();
  const layout = useLayout();
  const online = useOnline();
  const actions = useTonightActions(
    data,
    () => shell.go("library"),
    () => shell.go("library", { tab: "wish" }),
  );
  const { view } = data;
  const commands = useMemo(
    () => tonightCommands(view, actions),
    [view, actions],
  );
  useCommands("tonight", commands);
  const { tv } = useDisplay();
  const liveLoad = useLiveLoad();
  const peerKey = liveLoad.kind === "ready" && liveLoad.status.elsewhere ? `${liveLoad.status.elsewhere.appid}@${liveLoad.status.elsewhere.start}` : "";
  const { reload } = data;
  useEffect(() => {
    if (peerKey) void reload();
  }, [peerKey, reload]);
  const phone = usePhone();
  const rootRef = useFocusMemory("tonight");
  const move = useMoveMode(view?.up_next.items ?? NO_ITEMS, actions.move);
  const pad = useTonightPad(view, actions, move);
  const focused = useFocusedStop();
  usePrompts(
    "page",
    promptsFor("tonight", {
      live: !!view && view.now.state !== "idle",
      paused: view?.now.state === "paused",
      moving: move.active,
      queued: !!focused?.appid && !!view?.up_next.items.some((i) => i.appid === focused.appid),
      slot: focused?.slot,
      part: focused?.part,
    }),
  );

  const menuIndex =
    view && pad.menu
      ? view.up_next.items.findIndex((i) => i.appid === pad.menu?.appid)
      : -1;
  const menuItem =
    view && menuIndex >= 0 ? view.up_next.items[menuIndex] : null;

  if (!view && !data.error) return <Loading />;
  if (!view) return <Unavailable message={data.error} onRetry={() => void data.reload()} />;
  const idle = view.now.state === "idle";
  const elsewhere = idle && liveLoad.kind === "ready" ? liveLoad.status.elsewhere : null;
  const queue = { ...view.up_next, items: [...move.items] };
  const queueActions = {
    onOpen: (id: string) => (move.active ? move.drop() : tv && pressedByPad() ? void actions.play(id) : actions.openGame(id)),
    onPlay: (id: string) => void actions.play(id),
    onMove: (id: string, to: number) => void actions.move(id, to),
    onRemove: (id: string) => void actions.remove(id),
  };
  const picks = <Picks picks={view.picks} live={!idle} without={tv && idle ? view.now.game?.appid : undefined} startHere={!view.now.game} onOpen={actions.openGame} onPlay={(id) => void actions.play(id)} />;
  const plan = <Plan plan={view.plan} onLanes={(n) => void actions.lanes(n)} onOpen={actions.openGame} onGoal={(h) => void actions.goal(h)} />;
  const week = <Week week={view.week} top={top} lately={view.lately} onGoal={(h) => void actions.goal(h)} onOpen={actions.openGame} onRemind={(tile) => void actions.remind(tile)} />;
  const radar = <Radar radar={view.radar} onOpen={actions.openGame} onAdd={(i) => void actions.add(i)} onAlert={(i) => void actions.alert(i)} onWishlist={actions.openWishlist} onAll={() => shell.openDialog({ kind: "coming" })} onGoal={(appids, item) => void actions.goalBefore(appids, item)} />;
  const pricesPanel = <Prices onOpen={actions.openGame} onWishlist={actions.openWishlist} wishlistEmpty={radarEmpty(view.radar)} />;
  const goalsPanel = <Goals goals={view.goals} onPlay={(id) => void actions.play(id)} onOpen={actions.openGame} onPutFirst={(id) => void actions.putFirst(id)} onStop={(id) => void actions.stopGoal(id)} live={view.now.state === "idle" ? null : (view.now.game?.appid ?? null)} />;
  const nightsPanel = <Nights data={nights} />;
  const timeline = <QueueTimeline view={queue} plan={view.plan} carrying={move.appid} hover={layout.desk} onLibrary={actions.openLibrary} onLanes={(n) => void actions.lanes(n)} onGoal={(h) => actions.goal(h)} onPreview={actions.previewPlan} {...queueActions} />;
  return (
    <div
      ref={rootRef}
      className="tn"
      data-two-col={layout.twoCol}
      data-screen-label="Tonight"
      data-phone-plan={phone || undefined}
    >
      {actions.flash}
      {!online && <OfflineBanner />}
      {layout.mobile && !tv && <PullSearch />}
      <PageHeader header={view.header} />
      {!tv && <NeedsLine />}
      <div className={tv ? "tn-tv-top" : undefined}>
        {elsewhere ? (
          <ElsewhereCard compact={phone} elsewhere={elsewhere} game={view.now.elsewhere} onOpen={() => actions.openGame(elsewhere.appid)} />
        ) : (
        <NowCard
          compact={phone}
          now={view.now}
          fetchedAt={data.fetchedAt}
          actions={{
            onOpen: () => view.now.game && actions.openGame(view.now.game.appid),
            onPlay: (id) => void actions.play(id),
            onStop: () => void actions.stop(),
            onDiscard: () => void actions.discard(),
            onTogglePause: () => void actions.togglePause(),
            onSwap: actions.swap,
            onLog: actions.log,
          }}
        />
        )}
        {tv && picks}
      </div>
      {pad.menu && menuItem && (
        <TvQueueMenu
          name={menuItem.name}
          index={menuIndex}
          count={view.up_next.items.length}
          onEarlier={() => void actions.move(menuItem.appid, menuIndex - 1)}
          onLater={() => void actions.move(menuItem.appid, menuIndex + 1)}
          onRemove={() => void actions.remove(menuItem.appid)}
          onCarry={() => move.start(menuItem.appid)}
          onClose={pad.closeMenu}
        />
      )}
      <div className="tn-wide">
        {tv ? (
          <PanelGrid tab="tonight" padArrange={false}>
            <UpNext view={queue} carrying={move.appid} wide={!layout.mobile} hover={layout.desk} onLibrary={actions.openLibrary} {...queueActions} />
            {goalsPanel}
            {plan}
            {week}
            {radar}
            {pricesPanel}
            {nightsPanel}
          </PanelGrid>
        ) : phone ? (
          <PanelGrid tab="tonight">
            {timeline}
            {goalsPanel}
            {week}
            {radar}
            {pricesPanel}
            {nightsPanel}
          </PanelGrid>
        ) : (
          <PanelGrid tab="tonight">
            {idle && picks}
            {goalsPanel}
            {week}
            {radar}
            {pricesPanel}
            {timeline}
            {nightsPanel}
            {!idle && picks}
          </PanelGrid>
        )}
      </div>
    </div>
  );
}
