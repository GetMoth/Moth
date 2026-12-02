import { useShell, useLayer } from "../../shell/context";
import { Deferred } from "../../shell/Deferred";
import { lazyNamed } from "../../shell/lazyLoad";

const OpenSheet = lazyNamed(() => import("./CardSheet"), "OpenSheet");

export function GameSheet() {
  const { game, dialog, closeGame } = useShell();
  const close = () => {
    if (!dialog) closeGame();
  };
  useLayer("game", game !== null, close);
  return game === null ? null : (
    <Deferred>
      <OpenSheet key={game} appid={game} onClose={close} />
    </Deferred>
  );
}
