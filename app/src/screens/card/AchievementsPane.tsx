import type { AchievementsTab } from "../../bindings/AchievementsTab";
import { Icon } from "../../components/Icon";
import { pct } from "./colours";
import { t } from "../../i18n/t";

const highlightsList = () =>
  [
    { key: "rarest", label: t("Rarest"), icon: "diamond" },
    { key: "next_easiest", label: t("Next easiest"), icon: "target" },
    { key: "last", label: t("Latest"), icon: "trophy" },
  ] as const;

/** The card's Achievements tab: progress, the rarity bands when the store gives percentages, and three highlights. */
export function AchievementsPane({ tab }: { tab: AchievementsTab }) {
  const highlights = highlightsList().filter((h) => tab[h.key]);
  return (
    <div className="cd-pane cd-ach-pane">
      <div className="cd-ach-total">
        <span className="cd-ach-n">{tab.line}</span>
        <span className="cd-ach-bar" role="img" aria-label={t("{} unlocked", tab.percent_label)}>
          <span style={{ width: pct(tab.percent / 100) }} />
        </span>
        <span className="cd-ach-pct">{tab.percent_label}</span>
      </div>
      {tab.bands.length > 0 && (
        <ul className="cd-ach-bands" aria-label={t("By rarity")}>
          {tab.bands.map((b) => (
            <li key={b.key} className="cd-ach-band">
              <span className="cd-ach-band-name">{b.label}</span>
              <span className="cd-ach-band-range">{b.range}</span>
              <span className="cd-ach-bar" aria-hidden="true">
                <span style={{ width: pct(b.fill) }} />
              </span>
              <span className="cd-ach-band-n">{b.count_label}</span>
            </li>
          ))}
        </ul>
      )}
      {highlights.length > 0 && (
        <ul className="cd-ach-list">
          {highlights.map((h) => (
            <li key={h.key} className="cd-ach" data-rare={h.key === "rarest"}>
              <span className="cd-ach-ico">
                <Icon name={h.icon} fill={h.key !== "next_easiest"} />
              </span>
              <span className="cd-ach-text">
                <span className="cd-ach-sub">{h.label}</span>
                <span className="cd-ach-name">{tab[h.key]}</span>
              </span>
            </li>
          ))}
        </ul>
      )}
      <span className="cd-note">{tab.source}</span>
    </div>
  );
}
