import { useState } from "react";
import type { AchievementLine } from "../../bindings/AchievementLine";
import type { OverviewAchievements } from "../../bindings/OverviewAchievements";
import { Icon } from "../../components/Icon";
import { SideSheet } from "../../components/SideSheet";
import { useLayer } from "../../shell/context";
import { useDisplay } from "../../shell/display";
import { pct } from "./colours";
import { t, tp } from "../../i18n/t";

function Line({ a }: { a: AchievementLine }) {
  const sub = [a.percent_label && t("{} of players", a.percent_label), a.unlocked_on].filter(Boolean).join(" · ");
  return (
    <li className="cd-ach" data-rare={a.rarest} data-locked={!a.unlocked}>
      <span className="cd-ach-ico">
        <Icon name={a.rarest ? "diamond" : a.unlocked ? "trophy" : "lock-simple"} fill={a.unlocked} />
      </span>
      <span className="cd-ach-text">
        <span className="cd-ach-name">{a.name ?? (a.unlocked ? t("Achievement earned") : t("Still locked"))}</span>
        {sub && <span className="cd-ach-sub">{sub}</span>}
      </span>
      {a.rarest && <span className="cd-ach-tag">{t("Rarest")}</span>}
    </li>
  );
}

function Total({ a }: { a: OverviewAchievements }) {
  const [earned, total] = [a.earned, a.total];
  return (
    <div className="cd-ach-total">
      <span className="cd-ach-n">
        {earned}
        <span> / {total}</span>
      </span>
      <span className="cd-ach-bar">
        <span style={{ width: pct(a.percent / 100) }} />
      </span>
    </div>
  );
}

/**
 * Achievements end the Overview and exist only when the store has them (1c). The sheet behind "See all" lists every one, earned first,
 * rarest first within each.
 */
export function AchievementsSection({ achievements: a, name, seeAllOnly = false }: { achievements: OverviewAchievements; name: string; seeAllOnly?: boolean }) {
  const [all, setAll] = useState(false);
  const { tv } = useDisplay();
  useLayer("sheet", all, () => setAll(false));
  const shown = a.latest.length > 0 ? a.latest.slice(0, 3) : [];
  const rarest = a.rarest && !shown.some((s) => s.id === a.rarest?.id && s.id !== "") ? a.rarest : null;
  const locked = Math.max(0, a.total - a.earned);
  const sheet = all && (
    <SideSheet label={t("Achievements for {}", name)} full={tv} onClose={() => setAll(false)}>
      <h3 className="cd-ach-title">{t("Achievements")}</h3>
      <Total a={a} />
      <ul className="cd-ach-list">
        {a.all.map((s, i) => (
          <Line key={`${s.id}-${i}`} a={s} />
        ))}
      </ul>
      <span className="cd-note">{a.source}</span>
    </SideSheet>
  );
  if (seeAllOnly) {
    return (
      <>
        <button type="button" className="cd-link cd-ach-all" onClick={() => setAll(true)}>
          {a.see_all_label}
        </button>
        {sheet}
      </>
    );
  }
  return (
    <section className="cd-sec" aria-label={t("Achievements")}>
      <div className="cd-sec-head">
        <span className="cd-label">{t("Achievements")}</span>
        <button type="button" className="cd-link" onClick={() => setAll(true)}>
          {a.see_all_label}
        </button>
      </div>
      <Total a={a} />
      {(shown.length > 0 || rarest) && (
        <ul className="cd-ach-list">
          {shown.map((s, i) => (
            <Line key={`${s.id}-${i}`} a={s} />
          ))}
          {rarest && <Line a={rarest} />}
        </ul>
      )}
      {locked > 0 && (
        <span className="cd-ach-more">
          <Icon name="lock-simple" /> {tp(locked, "{} more to unlock", "{} more to unlock")}
        </span>
      )}
      {sheet}
    </section>
  );
}
