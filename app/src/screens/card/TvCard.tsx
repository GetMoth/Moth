import "../../styles/tv-card.css";
import { useRef, type ReactNode } from "react";
import type { GameCardView } from "../../bindings/GameCardView";
import { Button } from "../../components/Button";
import { Cover } from "../../components/Cover";
import { usePadAction, usePadTabs } from "../../pad/usePadAction";
import { useShell } from "../../shell/context";
import { CopiesWithLogos, ElsewhereLine } from "./CardHeader";
import type { CardMutations } from "./useCardMutations";
import { t } from "../../i18n/t";

type Props = { card: GameCardView; tabs: ReadonlyArray<GameCardView["tabs"][number]>; mutations: CardMutations; tab: string; onTab: (key: string) => void; onClose: () => void; status: ReactNode; children: ReactNode };

/**
 * The game card on a TV or Deck (frame 2b): two columns. Who it is on the left (cover with moths, status, name); what to do on the
 * right (the action row, then the sections, children). Play holds focus first, Down reaches the tabs, LB and RB (and LT and RT)
 * change section, X toggles Up next, Y opens the status list, B goes back to the cover the card was opened from.
 */
export function TvCard({ card, tabs, mutations, tab, onTab, onClose, status, children }: Props) {
  const { keyCtx } = useShell();
  const { header, actions } = card;
  const who = useRef<HTMLDivElement>(null);
  const onTop = () => keyCtx().topLayer === "game";
  const opts = { overLayers: true };

  usePadAction("pad-x", () => (onTop() && actions.up_next ? (mutations.toggleUpNext(), true) : false), opts);
  usePadAction(
    "pad-y",
    () => {
      if (!onTop()) return false;
      const chip = who.current?.querySelector<HTMLButtonElement>("button");
      chip?.focus();
      chip?.click();
      return true;
    },
    opts,
  );
  usePadTabs(
    (d) => {
      if (!onTop()) return false;
      const at = tabs.findIndex((tb) => tb.key === tab);
      const next = tabs[Math.min(tabs.length - 1, Math.max(0, at + d))];
      if (next) onTab(next.key);
      return true;
    },
    true,
    true,
  );

  return (
    <>
      <Button variant="ghost" icon="arrow-left" className="tvcard-back" data-pad-skip="" onClick={onClose}>
        {t("Back")}
      </Button>
      <section className="tvcard">
        <div className="tvcard-who">
          <Cover name={header.name} appid={header.appid} glow={header.glow} live={header.live} tvSwarm width="calc(300 * var(--tv-u))" radius="calc(16 * var(--tv-u))" />
          <div ref={who} className="tvcard-status">
            {status}
          </div>
          <h2 className="cd-name">{header.name}</h2>
          <span className="cd-meta">{header.meta}</span>
          {header.copies && <CopiesWithLogos copies={header.copies} />}
        </div>
        <div className="tvcard-main">
          <ElsewhereLine header={header} />
          {children}
        </div>
      </section>
    </>
  );
}
