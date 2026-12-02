import { useEffect, useMemo, useState } from "react";
import { Button } from "../../components/Button";
import { LoadFailed } from "../../components/LoadFailed";
import { coverImage } from "../../components/coverImage";
import { yearWall } from "../../fx/yearWall";
import { promptsFor } from "../../pad/prompts";
import { usePadAction, usePadTabs } from "../../pad/usePadAction";
import { usePrompts } from "../../pad/usePrompts";
import { useFocusMemory } from "../../shell/focusMemory";
import { useShell } from "../../shell/context";
import { useOverlays } from "../../shell/overlayContext";
import "../../styles/year.css";
import "../../styles/year-tabs.css";
import "../../styles/year-progress.css";
import "../../styles/tv-year.css";
import { CollectionTab } from "./CollectionTab";
import { GamesTab } from "./GamesTab";
import { OverviewTab } from "./OverviewTab";
import { PlatformsTab } from "./PlatformsTab";
import { TabBoundary } from "./TabBoundary";
import { TasteTab } from "./TasteTab";
import { TimeTab } from "./TimeTab";
import { useLayout } from "../../shell/layoutContext";
import { defaultQueryFor, useYearData } from "./useYearData";
import { Period, YearBar } from "./YearBar";
import { stepChart } from "./chartFocus";
import { tabs, yearTabOf, type YearTabId } from "./yearTabs";
import { YearCard } from "./YearCard";
import type { RewindScopeRef } from "../../bindings/RewindScopeRef";
import { usePhone } from "../../shell/usePhonePlatform";
import type { YearView } from "../../bindings/YearView";
import { t } from "../../i18n/t";

function Fallback({ message, onRetry, onDefault, showDefault }: { message: string | null; onRetry: () => void; onDefault: () => void; showDefault: boolean }) {
  return (
    <section className="m-page" aria-busy={!message} aria-labelledby="yr-fallback-h">
      <h1 id="yr-fallback-h" className="t-page-h1">
        {t("Stats")}
      </h1>
      {message && <LoadFailed message={t("Stats couldn't load. {}", message)} onRetry={onRetry} />}
      {message && showDefault && (
        <Button variant="ghost" onClick={onDefault}>
          {t("Back to this month")}
        </Button>
      )}
    </section>
  );
}

function wallOf(view: YearView): string[] {
  const covers = [...view.overview.months.flatMap((m) => (m.top ? [m.top] : [])), ...view.card.top];
  return yearWall(covers.map((c) => coverImage(c.name, c.appid)));
}

export function Year() {
  const data = useYearData();
  const layout = useLayout();
  const phone = usePhone();
  const shell = useShell();
  const overlays = useOverlays();
  const [tab, setTab] = useState<YearTabId>(() => yearTabOf(shell.requestedTab("year")));
  const { clearTab, requestedTab, navToken } = shell;
  const [seenToken, setSeenToken] = useState(navToken);
  if (seenToken !== navToken) {
    setSeenToken(navToken);
    const wanted = requestedTab("year");
    if (wanted) setTab(yearTabOf(wanted));
  }
  useEffect(() => clearTab(), [navToken, clearTab]);
  const [onRewind, setOnRewind] = useState(false);
  const TABS = tabs();
  const at = TABS.findIndex((x) => x.id === tab);
  usePrompts("page", promptsFor("year", { tab, prev: TABS[at - 1]?.label, next: TABS[at + 1]?.label, rewind: onRewind }));
  const rootRef = useFocusMemory(`year:${tab}`);
  usePadTabs((d) => {
    const next = TABS[at + d];
    if (next) setTab(next.id);
    return true;
  });
  const step = (dir: "left" | "right" | "up" | "down") => () => stepChart(document.activeElement, dir);
  usePadAction("pad-left", step("left"));
  usePadAction("pad-right", step("right"));
  usePadAction("pad-up", step("up"));
  usePadAction("pad-down", step("down"));
  const { view } = data;
  const wall = useMemo(() => (view ? wallOf(view) : []), [view]);
  const monthRewind = (r: RewindScopeRef) => ({ label: r.label, onPlay: () => shell.openRewind({ kind: "month", year: r.year, month: r.month }) });
  if (!view) return <Fallback message={data.error} onRetry={data.retry} onDefault={data.reset} showDefault={data.query !== defaultQueryFor(layout.mobile)} />;
  return (
    <div className="yr" data-screen-label="Year" ref={rootRef} onFocusCapture={(e) => setOnRewind((e.target as HTMLElement).getAttribute("data-focus-key") === "yr:rewind")}>
      <h1 className="yr-sr">{t("Stats")}</h1>
      {phone && <Period query={data.query} window={view.window} onPatch={data.patch} />}
      <YearCard card={view.card} wall={wall} onOpen={shell.openGame} onRewind={() => view.card.rewind.scope && shell.openRewind(view.card.rewind.scope)} onRewinds={overlays.openRewinds} onShare={overlays.openPublicPage} />
      <YearBar tab={tab} onTab={setTab} query={data.query} window={view.window} onPatch={data.patch} onRewinds={overlays.openRewinds} />
      <h2 className="yr-sr">{t("{} this period", TABS.find((x) => x.id === tab)?.label ?? "")}</h2>
      <TabBoundary tab={tab} scope={view}>
        {tab === "overview" && <OverviewTab overview={view.overview} rewind={monthRewind} onChapter={(chapter, year) => data.patch({ chapter, chapter_year: year ?? null })} onOpen={shell.openGame} onTab={setTab} />}
        {tab === "time" && <TimeTab time={view.time} />}
        {tab === "games" && <GamesTab games={view.games} empty={view.empty.games} />}
        {tab === "collection" && <CollectionTab collection={view.collection} empty={view.empty.collection} />}
        {tab === "platforms" && <PlatformsTab platforms={view.platforms} empty={view.empty.platforms} />}
        {tab === "taste" && <TasteTab taste={view.taste} empty={view.empty.taste} />}
      </TabBoundary>
    </div>
  );
}
