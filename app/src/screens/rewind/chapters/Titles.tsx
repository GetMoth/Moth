import { useEffect, useMemo, useState, type CSSProperties } from "react";
import type { TitleBadge } from "../../../bindings/TitleBadge";
import { Icon } from "../../../components/Icon";
import { LAYER_RANK } from "../../../pad/promptRegistry";
import { promptsFor } from "../../../pad/prompts";
import { usePrompts } from "../../../pad/usePrompts";
import { useDisplay } from "../../../shell/display";
import { useOptionalRewindActions } from "../actions";
import { MothHost, RwCover } from "../parts";
import { glyphs } from "../partsUtil";
import { Reveal } from "../reveal";
import { staggerAt } from "../revealUtil";
import type { BodyProps } from "../types";
import { t } from "../../../i18n/t";
import { themed } from "../../../components/themed";

const TEAL = "127,212,196";
const LISTED = 5;

function Lead({ badge }: { badge: TitleBadge }) {
  return (
    <div className="rwc-ti-hero" style={{ "--ch": glyphs(badge.figure ?? "") } as CSSProperties}>
      <div className="rwc-ti-art" data-cover={badge.cover !== null}>
        <MothHost n={14} size={1.5} pad={50} rgb={TEAL} after={0.7} />
        <Reveal kind="tilt" delay={0.2} className="rwa-fill">
          {badge.cover ? (
            <RwCover cover={badge.cover} className="rwc-ti-cover" />
          ) : (
            <span className="rwc-ti-disc">
              <Icon name={badge.icon} />
            </span>
          )}
        </Reveal>
      </div>
      {badge.figure && (
        <Reveal kind="pop" delay={0.4} className="rwc-ti-figure">
          {badge.figure}
        </Reveal>
      )}
    </div>
  );
}

function ListPrompts() {
  usePrompts("rewind-titles", promptsFor("rewind", { list: true }), LAYER_RANK);
  return null;
}

export function Titles({ chapter, body }: BodyProps<"titles">) {
  const { tv } = useDisplay();
  const actions = useOptionalRewindActions();
  const registerList = actions?.registerList;
  const all = useMemo(() => [body.lead, ...body.list], [body.lead, body.list]);
  const [leadKey, setLeadKey] = useState(body.lead.key);
  const [cursor, setCursor] = useState(0);
  const lead = all.find((c) => c.key === leadKey) ?? body.lead;
  const rest = all.filter((c) => c.key !== lead.key).slice(0, LISTED);

  useEffect(() => {
    if (!tv || !registerList) return;
    registerList({
      move: (d) => {
        setCursor((c) => Math.min(rest.length - 1, Math.max(0, c + d)));
        return rest.length > 0;
      },
      select: () => {
        const pick = rest[cursor];
        if (pick) setLeadKey(pick.key);
      },
    });
    return () => registerList(null);
  }, [tv, registerList, rest, cursor]);

  return (
    <div className="rwa rwc-ti">
      {tv && actions && rest.length > 0 && <ListPrompts />}
      <div className="rwc-ti-main">
        <Reveal as="span" className="rwa-kick rwc-teal">
          {t("Your titles · {} · {}", body.count_label, lead.category)}
        </Reveal>
        <Lead key={lead.key} badge={lead} />
        <Reveal as="h2" key={`n${lead.key}`} delay={0.6} className="rwc-ti-name">
          {lead.name}
        </Reveal>
        <Reveal as="p" key={`w${lead.key}`} delay={0.75} className="rwc-ti-why">
          {lead.why}
        </Reveal>
        <Reveal as="p" delay={0.9} className="rwc-note">
          {chapter.headline}
        </Reveal>
      </div>
      {rest.length > 0 && (
        <ul className="rwc-ti-list">
          {rest.map((tier, i) => (
            <Reveal as="li" key={tier.key} delay={staggerAt(0.5, i, 0.12)} className="rwc-ti-row" style={{ "--c": themed(tier.color) } as CSSProperties} data-focus={tv && i === cursor ? "" : undefined}>
              <button type="button" className="rwc-ti-pick" onClick={() => { setLeadKey(tier.key); setCursor(0); }}>
                <span className="rwc-ti-rf">{tier.figure ?? <Icon name={tier.icon} />}</span>
                <span className="rwc-ti-rb">
                  <span className="rwc-ti-rn">{tier.name}</span>
                  <span className="rwc-ti-rw">{tier.why}</span>
                </span>
              </button>
            </Reveal>
          ))}
        </ul>
      )}
    </div>
  );
}
