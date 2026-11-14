import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { FillHoursPrompt as Prompt } from "../bindings/FillHoursPrompt";
import { useShell } from "./context";
import { FillHoursAsk } from "./FillHoursAsk";
import { useFirstRunGate } from "./firstRunGate";
import { outranked } from "./keymap";
import { usePhonePlatform } from "./usePhonePlatform";

/**
 * Asks, once a sync has finished and on launch, about finished games that have no hours: one grid with all of them. An open grid stays
 * open (with what was typed) while a sync runs and merges the fresh list by game when the sync ends; "Not now" hides it until the next
 * sync ends, and nothing is stored. Waits for the arrivals question first. Never asks on a phone build: its hours come from the phone's own
 * play record and the baseline, and the card's Fix control stays.
 */
export function FillHoursPrompt({ scope }: { scope: string | null }) {
  const api = useApi();
  const [prompts, setPrompts] = useState<Prompt[]>([]);
  const [later, setLater] = useState(false);
  const wasSyncing = useRef(false);
  const blocked = useRef(false);
  const [shown, setShown] = useState(false);
  const seen = useRef<{ api: unknown; scope: string | null; held: boolean; revision: number } | null>(null);
  const { revision, topLayer } = useShell();
  const held = useFirstRunGate().active;
  const phone = usePhonePlatform(false);

  useEffect(() => {
    const prev = seen.current;
    seen.current = { api, scope, held, revision };
    if (prev && prev.api === api && prev.scope === scope && prev.held === held && prev.revision !== revision && !blocked.current) return;
    if (scope !== null) {
      wasSyncing.current = true;
      return;
    }
    if (held) return;
    const afterSync = wasSyncing.current;
    wasSyncing.current = false;
    let live = true;
    api.getArrivals().then(
      (arrivals) => (arrivals.prompts.length > 0 ? { prompts: [], blocked: true } : api.getFillHours().then((v) => ({ prompts: v.prompts, blocked: false }))),
    ).then(
      (v) => {
        if (!live) return;
        blocked.current = v.blocked;
        if (afterSync) setLater(false);
        setPrompts(v.prompts);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, scope, held, revision]);

  const settle = useCallback((appids: string[]) => setPrompts((all) => all.filter((p) => !appids.includes(p.appid))), []);
  const postpone = useCallback(() => setLater(true), []);

  const show = !phone && !held && !later && prompts.length > 0 && (shown || !outranked(topLayer));
  if (show !== shown) setShown(show);
  if (!show) return null;
  return <FillHoursAsk prompts={prompts} onSettled={settle} onLater={postpone} />;
}
