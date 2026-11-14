import { useApi } from "../../api";
import { useState } from "react";
import type { PicksView } from "../../bindings/PicksView";
import type { PickView } from "../../bindings/PickView";
import { messageOf } from "../../api/errors";
import { useToast } from "../../components/toast-context";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { usePanel } from "../../components/panelContext";
import { PanelBar, PanelHead } from "../../components/PanelParts";
import { SegmentedControl } from "../../components/SegmentedControl";
import { TIME_CHIPS } from "../../pad/focusedStop";
import { usePadTabs } from "../../pad/usePadAction";
import { useStops } from "../../pad/useStops";
import { CoverButton } from "./CoverButton";
import { t } from "../../i18n/t";

const TAG_ICONS: Record<string, string> = {
  "Finish tonight": "flag-checkered",
  "Keep going": "play",
  Relight: "lightbulb",
  "Start fresh": "sparkle",
  "Quick hit": "lightning",
  Dailies: "device-mobile",
};

function PickCard({ pick, start, first, onOpen, onPlay }: { pick: PickView; start: boolean; first: boolean; onOpen: () => void; onPlay: () => void }) {
  const { stop, skip } = useStops();
  return (
    <div className="tn-pick">
      <CoverButton name={pick.name} appid={pick.appid} filter={first ? "none" : "brightness(.85) saturate(.9)"} ring="0 0 0 1px color-mix(in srgb,var(--cover-glow, var(--c-violet)) 20%,transparent)" className="tn-pick-cover" onClick={onOpen} attrs={pick.not_installed ? stop("pick", pick.appid, "play", start) : skip} />
      <div className="tn-pick-body">
        <span className="tn-pick-tag">
          <Icon name={TAG_ICONS[pick.tag_key] ?? "play"} size={14} />
          {pick.tag}
        </span>
        <div className="tn-pick-name" title={pick.name}>
          {pick.name}
        </div>
        <div className="tn-pick-why">{pick.why}</div>
        {!pick.not_installed && (
          <Button variant="secondary" size="sm" icon="play" className="tn-pick-play" aria-label={t("Play {}", pick.name)} onClick={onPlay} {...stop("pick", pick.appid, "play", start)}>
            {t("Play")}
          </Button>
        )}
      </div>
    </div>
  );
}

export type PicksProps = {
  picks: PicksView;
  live: boolean;
  /** No hero game: the first pick's Play is where the pad starts. */
  startHere: boolean;
  /** The idle hero game: it already has the screen's Play, so the picks leave it out. */
  without?: string;
  onOpen: (appid: string) => void;
  onPlay: (appid: string) => void;
};

export function Picks({ picks, live, startHere, without, onOpen, onPlay }: PicksProps) {
  const api = useApi();
  const toast = useToast();
  const { tv } = useStops();
  const panel = usePanel("tn_picks", "l");
  const [slot, setSlot] = useState(() => picks.chosen ?? Math.min(1, picks.slots.length - 1));
  const [seenChosen, setSeenChosen] = useState(picks.chosen);
  if (seenChosen !== picks.chosen) {
    setSeenChosen(picks.chosen);
    if (picks.chosen != null) setSlot(picks.chosen);
  }
  const current = picks.slots[slot] ?? picks.slots[0];
  const shown = current?.picks.filter((p) => p.appid !== without) ?? [];
  // Picking a length (not the default) is what the opt-in "Time's up" note counts from; the last
  // chip, All evening, asks for no note.
  const pick = (i: number) => {
    setSlot(i);
    const chosen = picks.slots[i];
    if (chosen) void api.setTonightBudget(i === picks.slots.length - 1 ? 0 : chosen.hours, chosen.label).catch((e: unknown) => toast(messageOf(e)));
  };
  usePadTabs((d) => {
    const next = Math.max(0, Math.min(picks.slots.length - 1, slot + d));
    if (next !== slot) pick(next);
    return true;
  });
  return (
    <section aria-label={t("Tonight's picks")} className="tn-section pn tn-picks" {...panel?.props}>
      <PanelHead panel={panel} title={live ? t("Something else tonight?") : t("How long have you got?")} />
      <PanelBar actions={<SegmentedControl padSkip={tv} label={t("Time you have tonight")} className={TIME_CHIPS} value={String(slot)} onChange={(v) => pick(Number(v))} options={picks.slots.map((s, i) => ({ value: String(i), label: s.label }))} />}>
        <span>{t("Picked from Up next and what you're playing. Your sessions usually run {}.", picks.usual_label)}</span>
      </PanelBar>
      {picks.empty_note && shown.length === 0 && <p className="tn-empty">{picks.empty_note}</p>}
      <div className="tn-picks-grid">
        {shown.map((p, i) => (
          <PickCard key={p.appid} pick={p} start={startHere && i === 0} first={i === 0} onOpen={() => onOpen(p.appid)} onPlay={() => onPlay(p.appid)} />
        ))}
      </div>
    </section>
  );
}
