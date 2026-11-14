import { BEFORE_MOTH_BACKGROUND, brandColor, brandIdOf } from "../../brand/brands";
import type { BigStat } from "../../bindings/BigStat";
import type { Overview } from "../../bindings/Overview";
import type { ProgressBar } from "../../bindings/ProgressBar";
import type { TextPart } from "../../bindings/TextPart";
import type { WherePart } from "../../bindings/WherePart";
import type { WhereHours } from "../../bindings/WhereHours";
import { BrandLogo } from "../../components/BrandLogo";
import { useDisplay } from "../../shell/display";
import { TvBrand } from "../../tv/logos";
import { AchievementsSection } from "./AchievementsSection";
import { colourOf, pct } from "./colours";
import { PlanSection } from "./PlanSection";
import type { CardMutations } from "./useCardMutations";
import { t } from "../../i18n/t";

/** Played is pink, what is left amber, the third lavender (history); a late date is coral. */
const STAT_TONES = ["pink", "amber", "lavender"] as const;

export function Stats({ stats }: { stats: ReadonlyArray<BigStat> }) {
  return (
    <div className="cd-stats">
      {stats.map((s, i) => (
        <div key={s.label} className="cd-stat">
          <span className="cd-stat-v" data-tone={s.tone === "late" ? "late" : STAT_TONES[i]}>
            {s.value}
          </span>
          <span className="cd-stat-l">{s.label}</span>
        </div>
      ))}
    </div>
  );
}

/** The fill is what you have played; the cream mark is you, the teal mark is the credits for your pace. */
function Bar({ bar, played }: { bar: ProgressBar; played: string | undefined }) {
  const fill = bar.segments.reduce((sum, s) => sum + s.width, 0);
  const credits = bar.marks.find((m) => m.colour_key === "main");
  const others = bar.marks.filter((m) => m !== credits);
  return (
    <div className="cd-bar">
      <div className="cd-track">
        <span className="cd-fill" style={{ width: pct(fill) }} title={bar.segments.map((s) => s.label).join(" · ")} />
        {others.map((m) => (
          <span key={m.name} className="cd-mark" data-kind="other" title={`${m.name} ${m.hours_label}`} style={{ insetInlineStart: pct(m.at) }} />
        ))}
        <span className="cd-mark" data-kind="you" style={{ insetInlineStart: pct(fill) }} />
        {credits && <span className="cd-mark" data-kind="credits" style={{ insetInlineStart: pct(credits.at) }} />}
      </div>
      <div className="cd-legend cd-bar-legend">
        <span>{played ? t("You · {}", played) : t("You")}</span>
        {credits && (
          <span data-kind="credits">
            {t("Credits for you · {}", credits.hours_label)}
          </span>
        )}
      </div>
    </div>
  );
}

export function Sentence({ parts }: { parts: ReadonlyArray<TextPart> }) {
  if (parts.length === 0) return null;
  return (
    <p className="cd-say">
      {parts.map((p, i) =>
        p.mono ? (
          <span key={i} className="cd-mono">
            {p.text}
          </span>
        ) : (
          p.text
        ),
      )}
    </p>
  );
}

function partBackground(p: WherePart): string {
  if (p.kind === "before_moth") return BEFORE_MOTH_BACKGROUND;
  if (p.kind === "hand_logged") return brandColor("manual");
  return brandIdOf(p.logo ?? p.label) ? brandColor(p.logo ?? p.label) : colourOf(p.colour_key);
}

const partLogo = (p: WherePart): string | null => (p.kind === "device" ? (p.logo ?? p.label) : p.kind === "hand_logged" ? "manual" : null);

function Where({ where }: { where: WhereHours }) {
  const { tv } = useDisplay();
  if (where.bar.length === 0) return null;
  return (
    <section className="cd-sec" aria-label={t("Where your hours come from")}>
      <span className="cd-label">{t("Where your hours come from")}</span>
      <span className="cd-where-bar" role="img" aria-label={where.bar.map((p) => `${p.label} ${p.hours_label}`).join(", ")}>
        {where.bar.map((p) => (
          <span key={`${p.kind}-${p.label}`} data-kind={p.kind} title={`${p.label} · ${p.share_label}`} style={{ flex: Math.max(p.flex, 0.001), background: partBackground(p) }} />
        ))}
      </span>
      <div className="cd-legend">
        {where.bar.map((p) => {
          const logo = partLogo(p);
          return (
            <span key={`${p.kind}-${p.label}`} className="cd-legend-item">
              {logo ? tv ? <TvBrand id={logo} kind="row" /> : <BrandLogo id={logo} size={14} /> : <span className="cd-legend-sq" data-kind={p.kind} style={{ background: partBackground(p) }} />}
              {p.label} <b>{p.hours_label}</b>
              {p.tag && <span className="m-unofficial">{p.tag}</span>}
            </span>
          );
        })}
      </div>
      {where.note && <span className="cd-note">{where.note}</span>}
    </section>
  );
}

export function OverviewTab({ name, overview, mutations }: { name: string; overview: Overview; mutations: CardMutations }) {
  return (
    <div className="cd-pane">
      <div className="cd-block">
        <Stats stats={overview.stats} />
        {overview.bar && <Bar bar={overview.bar} played={overview.stats[0]?.value} />}
        <Sentence parts={overview.sentence} />
      </div>
      {overview.plan && <PlanSection plan={overview.plan} mutations={mutations} />}
      {overview.where_hours && <Where where={overview.where_hours} />}
      {overview.achievements && <AchievementsSection achievements={overview.achievements} name={name} />}
    </div>
  );
}
