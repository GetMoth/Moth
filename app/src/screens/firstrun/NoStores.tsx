import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunView } from "../../bindings/FirstRunView";
import { CountLine } from "../settings/CountParts";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Dust, MothSwarm } from "../../fx";
import { useShell } from "../../shell/context";
import { Dots } from "./parts";
import { useFocusOnEnter } from "./useLocalProfile";

export type NoStoresProps = { copy: FirstRunCopy; view: FirstRunView; busy: boolean; onCountShown: () => void; onStores: () => void; onFinish: () => void };

const THINGS = ["record", "timer", "calendar-check"];

/**
 * Frame 1n: with no stores there is nothing to reveal, so the reveal and the first three give way to what Moth will do from now
 * on. "Add a game you're playing" opens the ordinary add-game dialog; Look around first finishes setup with nothing picked.
 */
export function NoStores({ copy, view, busy, onCountShown, onStores, onFinish }: NoStoresProps) {
  const n = view.no_stores;
  const shell = useShell();
  const add = useFocusOnEnter<HTMLButtonElement>();
  if (!n) return null;
  return (
    <>
      <div className="fr-col fr-col-wide">
        <Dots copy={copy} step="starts_tonight" />
        <div className="fr-text fr-rise">
          <h2 className="fr-h2">{n.title}</h2>
          <p className="fr-body">{n.body}</p>
          <ul className="fr-things">
            {n.things.map((t, i) => (
              <li key={t}>
                <Icon name={THINGS[i] ?? "check"} />
                {t}
              </li>
            ))}
          </ul>
          <button ref={add} type="button" className="fr-addfield" onClick={() => shell.openDialog({ kind: "add" })}>
            <Icon name="magnifying-glass" />
            {n.action}
          </button>
        </div>
        <CountLine onShown={onCountShown} />
        <div className="fr-actions">
          <Button variant="ghost" className="fr-quiet fr-back" onClick={onStores}>
            {n.connect_label}
          </Button>
          <Button variant="ghost" className="fr-quiet" disabled={busy} onClick={onFinish}>
            {n.look_label}
          </Button>
        </div>
      </div>
      <div className="fr-side fr-side-slot">
        <Dust n={26} />
        <div className="fr-emptyslot">
          <MothSwarm n={5} size={1.1} pad={30} behind />
          <span>{n.slot_label}</span>
        </div>
      </div>
    </>
  );
}
