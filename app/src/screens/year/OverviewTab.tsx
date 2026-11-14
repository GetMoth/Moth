import type { OverviewView } from "../../bindings/OverviewView";
import type { RewindScopeRef } from "../../bindings/RewindScopeRef";
import { Button } from "../../components/Button";
import { PanelGrid } from "../../components/PanelGrid";
import { useShell } from "../../shell/context";
import { usePhone } from "../../shell/usePhonePlatform";
import { ChapterPanel, type MonthRewind } from "./ChapterPanel";
import { AtAGlance, ShelfBalanceSection } from "./Glance";
import { DaysPanel, StoryPanel, WentPanel } from "./OverviewPanels";
import type { YearTabId } from "./yearTabs";

export type OverviewTabProps = { overview: OverviewView; rewind: (scope: RewindScopeRef) => MonthRewind; onChapter: (month: number, year?: number) => void; onOpen: (appid: string) => void; onTab: (tab: YearTabId) => void };

function panelRewind(overview: OverviewView, rewind: OverviewTabProps["rewind"]): MonthRewind | null {
  const chapter = overview.chapter;
  const cell = overview.months.find((m) => m.month === chapter?.month && m.year === chapter?.year);
  return cell?.rewind ? rewind(cell.rewind) : null;
}

export function OverviewTab({ overview, rewind, onChapter, onOpen, onTab }: OverviewTabProps) {
  const shell = useShell();
  const phone = usePhone();
  const heading = overview.heading;
  if (!overview.chapter && overview.months.every((m) => m.empty)) {
    return (
      <div className="yr-tab">
        <div className="yr-empty-card" role="status">
          <p>{overview.empty_note}</p>
          <Button variant="secondary" icon="clock-counter-clockwise" onClick={() => shell.openDialog({ kind: "log" })}>
            {overview.add_missed}
          </Button>
        </div>
      </div>
    );
  }
  if (!phone) {
    return (
      <div className="yr-tab">
        <PanelGrid tab="overview">
          {overview.months.length > 0 && <DaysPanel overview={overview} onChapter={onChapter} />}
          {overview.chapter && <StoryPanel chapter={overview.chapter} rewind={panelRewind(overview, rewind)} onChapter={onChapter} onOpen={onOpen} />}
          {overview.chapter && <WentPanel chapter={overview.chapter} onOpen={onOpen} />}
          <AtAGlance cards={overview.glance} onTab={onTab} />
          <ShelfBalanceSection balance={overview.balance} />
        </PanelGrid>
      </div>
    );
  }
  return (
    <div className="yr-tab">
      {overview.months.length > 0 && (
        <section className="yr-section pn">
          <div className="yr-head">
            <h2>{heading}</h2>
            {!overview.progress && <p className="yr-lead">{overview.lead}</p>}
          </div>
          {overview.chapter && <ChapterPanel months={overview.months} progress={overview.progress} chapter={overview.chapter} rewind={panelRewind(overview, rewind)} onMonth={onChapter} onOpen={onOpen} />}
        </section>
      )}
      <AtAGlance cards={overview.glance} onTab={onTab} />
      <ShelfBalanceSection balance={overview.balance} />
    </div>
  );
}
