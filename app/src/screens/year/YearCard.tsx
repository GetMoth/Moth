import { useState, type KeyboardEvent } from "react";
import type { CardView } from "../../bindings/CardView";
import { Button } from "../../components/Button";
import { ProfilePicture } from "../../components/ProfilePicture";
import { YearCardFrame } from "../../fx/YearCardFrame";
import { MothSwarm } from "../../fx/MothSwarm";
import { useReducedMotion } from "../../fx/useReducedMotion";
import { useStops } from "../../pad/useStops";
import { useDisplay } from "../../shell/display";
import { useLayout } from "../../shell/layoutContext";
import { LogoMark } from "../../shell/LogoMark";
import { Art } from "./Art";
import { CardFoot } from "./CardFoot";
import { t } from "../../i18n/t";

export type YearCardProps = {
  card: CardView;
  wall: string[];
  onRewind: () => void;
  onRewinds: () => void;
  onShare: () => void;
  onOpen: (appid: string) => void;
};

function Avatar({ initial, url }: { initial: string; url: string | null }) {
  const still = useReducedMotion();
  return (
    <div className="yr-avatar">
      {!still && <MothSwarm pad={26} n={7} size={1} behind over />}
      <span className="yr-avatar-ring" aria-hidden="true" />
      <span className="yr-avatar-disc" aria-hidden="true">
        <ProfilePicture url={url}>{initial}</ProfilePicture>
      </span>
    </div>
  );
}

function Who({ card }: { card: CardView }) {
  const { identity } = card;
  return (
    <div className="yr-who">
      <Avatar initial={identity.initial} url={identity.avatar_url} />
      <div className="yr-who-text">
        <span className="yr-name">{identity.name}</span>
        {identity.handle && <span className="yr-handle">{identity.handle}</span>}
      </div>
    </div>
  );
}

function Hours({ card }: { card: CardView }) {
  const { delta } = card;
  return (
    <div className="yr-hours-row">
      <span className="yr-hours">{card.hours_label}</span>
      <span className="yr-hours-side">
        <span className="yr-range">{card.range_label}</span>
        {delta && (
          <span className="yr-delta-row">
            <span className="yr-delta" data-ahead={delta.ahead}>
              {delta.label}
            </span>
            {delta.note}
          </span>
        )}
      </span>
    </div>
  );
}

function Fan({ card, onOpen }: { card: CardView; onOpen: (appid: string) => void }) {
  const stops = useStops();
  const lead = card.top[0];
  return (
    <div className="yr-fan-wrap">
      <div className="yr-fan">
        {card.top.map((top) => (
          <button key={top.appid} type="button" className="yr-fan-card" data-rank={top.rank} aria-label={`${top.rank}. ${top.name}, ${top.hours_label}`} title={`${top.rank}. ${top.name}, ${top.hours_label}`} onClick={() => onOpen(top.appid)} {...stops.key(`yr:top:${top.appid}`)}>
            <Art appid={top.appid} name={top.name} />
          </button>
        ))}
      </div>
      {lead && (
        <span className="yr-fan-lead">
          <b>#1</b> {lead.name} <span>{lead.hours_label}</span>
        </span>
      )}
    </div>
  );
}

export function YearCard({ card, wall, onRewind, onRewinds, onShare, onOpen }: YearCardProps) {
  const stops = useStops();
  const { tv } = useDisplay();
  const { mobile } = useLayout();
  const [open, setOpen] = useState(false);
  const toggle = () => setOpen((o) => !o);
  return (
    <YearCardFrame wall={wall} label={card.kicker}>
      <div className="yr-card-top">
        <span className="yr-kicker">
          <LogoMark size={20} />
          {card.kicker}
        </span>
        {card.identity.can_share && <Button variant="ghost" iconOnly icon="share-network" aria-label={t("Share your card")} title={t("Share")} onClick={onShare} {...stops.key("yr:share")} />}
      </div>
      <div className="yr-card-main">
        <div className="yr-card-left">
          <Who card={card} />
          <Hours card={card} />
          <p
            className="yr-sentence"
            {...(mobile
              ? {
                  role: "button",
                  tabIndex: 0,
                  "aria-expanded": open,
                  "data-open": open,
                  onClick: toggle,
                  onKeyDown: (e: KeyboardEvent) => {
                    if (e.key !== "Enter" && e.key !== " ") return;
                    e.preventDefault();
                    toggle();
                  },
                }
              : {})}
          >
            {card.sentence}
          </p>
          <div className="yr-card-actions">
            <Button variant="primary" icon="play" disabled={!card.rewind.playable} onClick={onRewind} {...stops.key("yr:rewind", card.rewind.playable)}>
              {card.rewind.label}
            </Button>
            {(tv || mobile) && (
              <Button variant="ghost" icon="film-strip" onClick={onRewinds} {...stops.key("yr:rewinds", !card.rewind.playable)}>
                {t("Monthly recaps")}
              </Button>
            )}
          </div>
        </div>
        <Fan card={card} onOpen={onOpen} />
      </div>
      <CardFoot stats={card.stats} />
    </YearCardFrame>
  );
}
