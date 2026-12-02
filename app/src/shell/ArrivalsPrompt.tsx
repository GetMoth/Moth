import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { ArrivalPrompt } from "../bindings/ArrivalPrompt";
import type { ArrivalVerdict } from "../bindings/ArrivalVerdict";
import { useToast } from "../components/toast-context";
import { useShell } from "./context";
import { useFirstRunGate } from "./firstRunGate";
import { outranked } from "./keymap";
import { Deferred } from "./Deferred";
import { lazyNamed } from "./lazyLoad";
import { messageOf } from "./useUndoable";

const ArrivalsDialog = lazyNamed(() => import("../dialogs/ArrivalsDialog"), "ArrivalsDialog");

/**
 * Asks once a sync has finished, and on launch, whether a bundle that arrived was bought now or had before.
 * "Decide later" hides the question until the next sync ends; nothing is stored.
 */
export function ArrivalsPrompt({ scope }: { scope: string | null }) {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision, topLayer } = useShell();
  const [prompts, setPrompts] = useState<ArrivalPrompt[]>([]);
  const [busy, setBusy] = useState(false);
  const [later, setLater] = useState<string[]>([]);
  const [shown, setShown] = useState(false);
  const wasSyncing = useRef(false);
  const held = useFirstRunGate().active;

  useEffect(() => {
    if (scope !== null) {
      wasSyncing.current = true;
      return;
    }
    if (held) return;
    const afterSync = wasSyncing.current;
    wasSyncing.current = false;
    let live = true;
    api.getArrivals().then(
      (v) => {
        if (!live) return;
        if (afterSync) setLater([]);
        setPrompts(v.prompts);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, scope, held]);

  const waiting = scope === null && !held ? prompts.find((p) => !later.includes(p.id)) : undefined;
  const current = waiting && (shown || !outranked(topLayer)) ? waiting : undefined;
  if (!!current !== shown) setShown(!!current);

  const decideLater = useCallback(() => {
    if (current) setLater((ids) => [...ids, current.id]);
  }, [current]);

  const answer = (verdict: ArrivalVerdict) => {
    if (!current || busy) return;
    setBusy(true);
    api
      .answerArrivals(current.id, verdict)
      .then(
        (text) => {
          toast(text);
          setPrompts((all) => all.filter((p) => p.id !== current.id));
          bumpRevision();
        },
        (e: unknown) => {
          toast(messageOf(e));
        },
      )
      .finally(() => setBusy(false));
  };

  if (!current) return null;
  return (
    <Deferred>
      <ArrivalsDialog prompt={current} busy={busy} onAnswer={answer} onLater={decideLater} />
    </Deferred>
  );
}
