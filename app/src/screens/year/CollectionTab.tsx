import { PanelGrid } from "../../components/PanelGrid";
import type { CollectionView } from "../../bindings/CollectionView";
import { useShell } from "../../shell/context";
import { Era, Flow } from "./CollectionFlow";
import { Lengths, People, Shelf, Summary } from "./CollectionShelf";
import { TabBody } from "./parts";

export function CollectionTab({ collection, empty }: { collection: CollectionView; empty: string }) {
  const { openGame } = useShell();
  const { summary, flow, era, shelf, people, lengths } = collection;
  return (
    <TabBody empty={empty} sections={[summary, flow, era, shelf, people, lengths]}>
      <PanelGrid tab="collection">
        {summary && <Summary summary={summary} />}
        {flow && <Flow chart={flow} />}
        {era && <Era chart={era} onOpen={openGame} />}
        {shelf && <Shelf chart={shelf} onOpen={openGame} />}
        {people && <People chart={people} onOpen={openGame} />}
        {lengths && <Lengths chart={lengths} />}
      </PanelGrid>
    </TabBody>
  );
}
