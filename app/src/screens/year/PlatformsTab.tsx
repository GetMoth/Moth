import { PanelGrid } from "../../components/PanelGrid";
import type { PlatformsView } from "../../bindings/PlatformsView";
import { useShell } from "../../shell/context";
import { TabBody } from "./parts";
import { Library, Stores, StatusGames } from "./PlatformsParts";

export function PlatformsTab({ platforms, empty }: { platforms: PlatformsView; empty: string }) {
  const { openGame } = useShell();
  const { stores, library, games } = platforms;
  return (
    <TabBody empty={empty} sections={[stores, library, games]}>
      <PanelGrid tab="platforms">
        {stores && <Stores chart={stores} onOpen={openGame} />}
        {library && <Library chart={library} />}
        {games && <StatusGames chart={games} onOpen={openGame} />}
      </PanelGrid>
    </TabBody>
  );
}
