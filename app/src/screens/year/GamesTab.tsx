import { PanelGrid } from "../../components/PanelGrid";
import type { GamesView } from "../../bindings/GamesView";
import { useShell } from "../../shell/context";
import { Hltb, Spans, Treemap } from "./GamesCharts";
import { Comebacks, Records } from "./GamesRecords";
import { TabBody } from "./parts";

export function GamesTab({ games, empty }: { games: GamesView; empty: string }) {
  const { openGame } = useShell();
  const { records, comebacks, treemap, spans, hltb } = games;
  const charts = [treemap, spans, hltb];
  return (
    <TabBody empty={empty} sections={[records, comebacks, ...charts]}>
      <PanelGrid tab="games">
        {records && <Records records={records} onOpen={openGame} />}
        {comebacks && comebacks.items.length > 0 && <Comebacks comebacks={comebacks} onOpen={openGame} />}
        {treemap && <Treemap chart={treemap} onOpen={openGame} />}
        {spans && <Spans chart={spans} onOpen={openGame} />}
        {hltb && <Hltb chart={hltb} onOpen={openGame} />}
      </PanelGrid>
    </TabBody>
  );
}
