import { useMemo, useState, type CSSProperties } from "react";
import type { FirstRunCandidate } from "../../bindings/FirstRunCandidate";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunPick } from "../../bindings/FirstRunPick";
import type { FirstRunSlot } from "../../bindings/FirstRunSlot";
import type { FirstRunView } from "../../bindings/FirstRunView";
import { CountLine } from "../settings/CountParts";
import { Button } from "../../components/Button";
import { CoverArt } from "../../components/CoverArt";
import { Icon } from "../../components/Icon";
import { Dots } from "./parts";
import { nextOption } from "./picks";
import { useScreenActions } from "./screenActions";
import { useFocusOnEnter } from "./useLocalProfile";

export type FirstThreeProps = { copy: FirstRunCopy; view: FirstRunView; busy: boolean; onCountShown: () => void; onBack: () => void; onFinish: (picks: string[], startFirst: boolean) => void };

const SLOT_LOOK: Record<FirstRunSlot, { icon: string; colour: string }> = {
  nearly_done: { icon: "flag-checkered", colour: "var(--c-teal)" },
  short_and_installed: { icon: "timer", colour: "var(--c-amber)" },
  closest_to_what_you_love: { icon: "heart", colour: "var(--c-pink)" },
  installed_and_waiting: { icon: "download-simple", colour: "var(--c-violet)" },
};

const optionsOf = (p: FirstRunPick): FirstRunCandidate[] => [p, ...p.alternates];

/**
 * Frame 1f. Swap cycles a slot through the alternates Rust sent with it, so nothing is asked again. The plan line was written
 * for the original three, so after a Swap it gives way to Rust's honest line that the dates change.
 */
export function FirstThree({ copy, view, busy, onCountShown, onBack, onFinish }: FirstThreeProps) {
  const t = view.first_three;
  const [chosen, setChosen] = useState<(string | undefined)[]>([]);
  const primary = useFocusOnEnter<HTMLButtonElement>();
  const picks = useMemo(() => {
    const taken = new Set<string>();
    return (t?.picks ?? []).map((p, i) => {
      const options = optionsOf(p);
      let at = options.findIndex((o) => o.appid === chosen[i]);
      if (at < 0 || taken.has(options[at]?.appid ?? "")) at = options.findIndex((o) => !taken.has(o.appid));
      if (at < 0) at = 0;
      const shown = options[at] ?? p;
      taken.add(shown.appid);
      return { pick: p, shown, at };
    });
  }, [t, chosen]);
  const ids = picks.map((p) => p.shown.appid);
  const swapped = picks.some((p) => p.at > 0);
  const canSwapAt = (slot: number) => {
    const p = picks[slot];
    return !!p && nextOption(optionsOf(p.pick), p.at, new Set(ids.filter((_, j) => j !== slot))) !== p.at;
  };
  const swap = (slot: number) => {
    const p = picks[slot];
    if (!p) return;
    const taken = new Set(ids.filter((_, i) => i !== slot));
    const to = optionsOf(p.pick)[nextOption(optionsOf(p.pick), p.at, taken)];
    setChosen(() => {
      const next = picks.map((x) => x.shown.appid as string | undefined);
      next[slot] = to?.appid;
      return next;
    });
  };
  useScreenActions({
    primary: () => {
      if (!busy && picks[0]) onFinish(ids, true);
    },
    swap: (from) => {
      const focused = Number((from?.closest<HTMLElement>(".fr-pick"))?.dataset["index"]);
      const slot = Number.isInteger(focused) && canSwapAt(focused) ? focused : picks.findIndex((_, i) => canSwapAt(i));
      if (slot >= 0) swap(slot);
    },
  });
  if (!t) return null;
  const lead = picks[0];
  const primaryText = lead && t.picks[0] && t.primary.endsWith(t.picks[0].name) ? `${t.primary.slice(0, t.primary.length - t.picks[0].name.length)}${lead.shown.name}` : t.primary;

  return (
    <>
      <div className="fr-three-head">
        <Dots copy={copy} step="first_three" />
        <h2 className="fr-h2">{t.title}</h2>
        <p className="fr-body">{t.body}</p>
      </div>
      <ol className="fr-picks">
        {picks.map(({ pick, shown }, i) => {
          const look = SLOT_LOOK[pick.slot];
          const style = { "--slot": look.colour, animationDelay: `${i * 120}ms` } as CSSProperties;
          const canSwap = canSwapAt(i);
          return (
            <li key={`${pick.slot}-${i}`} className="fr-pick" style={style} data-slot={pick.slot} data-index={i}>
              <div className="fr-pick-cover">
                <span className="fr-pick-pool" aria-hidden="true" />
                <span className="fr-pick-art" role="img" aria-label={shown.name}>
                  <CoverArt name={shown.name} appid={shown.appid} />
                </span>
                <span className="fr-pick-pos" aria-hidden="true">
                  {i + 1}
                </span>
              </div>
              <div className="fr-pick-body">
                <span className="fr-pick-tag">
                  <Icon name={look.icon} />
                  {pick.tag}
                </span>
                <h3 className="fr-pick-name">{shown.name}</h3>
                <span className="fr-pick-left">
                  <span className="fr-pick-time" data-pending={shown.left_hours === null || undefined}>
                    {shown.left_label}
                  </span>
                  <span className="fr-pick-source">{shown.source_line}</span>
                </span>
                <span className="fr-pick-why">{shown.why}</span>
                <Button variant="ghost" className="fr-quiet fr-swap" icon="arrows-clockwise" disabled={!canSwap} aria-label={`${t.swap_label} ${shown.name}`} onClick={() => swap(i)}>
                  {t.swap_label}
                </Button>
              </div>
            </li>
          );
        })}
      </ol>
      <p className="fr-planline" data-swapped={swapped || undefined}>
        <Icon name="flag-checkered" fill />
        {swapped ? t.swapped_line : t.plan_line}
      </p>
      <CountLine onShown={onCountShown} />
      <div className="fr-three-actions">
        <Button variant="ghost" className="fr-quiet fr-back" onClick={onBack}>
          {view.stores.back_label}
        </Button>
        <Button variant="ghost" className="fr-quiet" disabled={busy} onClick={() => onFinish(ids, false)}>
          {t.look_label}
        </Button>
        {lead && (
          <Button ref={primary} variant="primary" className="fr-primary" icon="play" iconFill disabled={busy} onClick={() => onFinish(ids, true)}>
            {primaryText}
          </Button>
        )}
      </div>
    </>
  );
}
