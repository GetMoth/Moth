import { PanelGrid } from "../../components/PanelGrid";
import type { TasteView } from "../../bindings/TasteView";
import { useShell } from "../../shell/context";
import { TabBody } from "./parts";
import { Backlog, Genres, Hero } from "./TasteParts";

export function TasteTab({ taste, empty }: { taste: TasteView; empty: string }) {
  const { openGame } = useShell();
  const { hero, genres, backlog } = taste;
  return (
    <TabBody empty={empty} sections={[hero, genres, backlog]}>
      <PanelGrid tab="taste">
        {hero && <Hero hero={hero} onOpen={openGame} />}
        {genres && <Genres chart={genres} onOpen={openGame} />}
        {backlog && backlog.cards.length > 0 && <Backlog backlog={backlog} onOpen={openGame} />}
      </PanelGrid>
    </TabBody>
  );
}
