import { useId, useState } from "react";
import { BEFORE_MOTH_BACKGROUND, brandColor, brandIdOf } from "../../brand/brands";
import type { BigStat } from "../../bindings/BigStat";
import type { CardLengths } from "../../bindings/CardLengths";
import type { MainTimeEntry } from "../../bindings/MainTimeEntry";
import { Button } from "../../components/Button";
import { Input } from "../../components/Input";
import { SegmentedControl } from "../../components/SegmentedControl";
import { MAX_FILL_HOURS, parseHours } from "../../dialogs/fillHoursParse";
import type { Overview } from "../../bindings/Overview";
import type { ProgressBar } from "../../bindings/ProgressBar";
import type { TextPart } from "../../bindings/TextPart";
import type { WherePart } from "../../bindings/WherePart";
import type { WhereHours } from "../../bindings/WhereHours";
import { BrandLogo } from "../../components/BrandLogo";
import { AchievementsSection } from "./AchievementsSection";
import { Fold } from "./Fold";
import { PlanSection } from "./PlanSection";
import { TimeSource } from "../../components/TimeSource";
import { MARK_OF, chipBasis, chosenLength } from "./lengthChoice";
import { useDisplay } from "../../shell/display";
import { useOverlays } from "../../shell/overlayContext";
import { TvBrand } from "../../tv/logos";
import { colourOf, pct } from "./colours";
import type { DealsView } from "../../bindings/DealsView";
import { CardPrice } from "./CardPrice";
import type { CardMutations } from "./useCardMutations";
import { t } from "../../i18n/t";

/** Played is pink, what is left amber, the third lavender (history); a late date is coral. */
const STAT_TONES = ["pink", "amber", "lavender"] as const;

export function Stats({ stats, lengths = null, achievements = null, onAchievements }: { stats: ReadonlyArray<BigStat>; lengths?: CardLengths | null; achievements?: Overview["achievements"]; onAchievements?: () => void }) {
  const basis = lengths ? chipBasis(lengths) : null;
  return (
    <div className="cd-stats" data-cols={achievements ? 4 : 3}>
      {stats.map((s, i) => (
        <div key={s.label} className="cd-stat">
          <span className="cd-stat-v" data-tone={s.tone === "late" ? "late" : STAT_TONES[i]}>
            {s.value}
          </span>
          <span className="cd-stat-l">{s.label}</span>
          {i === 1 && basis && <TimeSource basis={basis} />}
        </div>
      ))}
      {achievements && (
        <button type="button" className="cd-stat cd-stat-btn" onClick={onAchievements} aria-label={t("Achievements, {} of {}. Open", String(achievements.earned), String(achievements.total))}>
          <span className="cd-stat-v" data-tone="lavender">
            {achievements.earned}
            <span className="cd-stat-of">/{achievements.total}</span>
          </span>
          <span className="cd-stat-l">{t("Achievements")}</span>
        </button>
      )}
    </div>
  );
}

/** One place to pick which length counts: each option names its length and hours. */
function LengthSwitch({ lengths, onChoose }: { lengths: CardLengths; onChoose: (key: string) => void }) {
  const { choice } = lengths;
  if (!choice.enabled) return choice.note ? <span className="cd-note">{choice.note}</span> : null;
  return (
    <div className="cd-len-switch" data-testid="length-choice">
      <SegmentedControl label={choice.label} value={choice.selected} options={choice.options.map((o) => ({ value: o.key, label: o.hours_label ? `${o.label} ${o.hours_label}` : o.label }))} onChange={onChoose} />
    </div>
  );
}

/** Played against the length that counts: full is that length, so the bar and the Time left number tell the same story. */
function Bar({ bar, lengths, played }: { bar: ProgressBar; lengths: CardLengths | null; played: string | undefined }) {
  const fill = bar.segments.reduce((sum, s) => sum + s.width, 0);
  const chosen = lengths ? chosenLength(lengths) : null;
  const end = bar.marks.find((m) => m.colour_key === (chosen ? MARK_OF[chosen.key] : "main"));
  const share = end && end.at > 0 ? Math.min(1, fill / end.at) : fill;
  const label = chosen ? t("{} played of {}", played ?? "", `${chosen.hours} ${chosen.name}`) : (played ?? "");
  return (
    <div className="cd-bar" role="img" aria-label={label} title={label}>
      <div className="cd-track">
        <span className="cd-fill" style={{ width: pct(share) }} />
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
    <section className="cd-sec" aria-label={t("Hours by source")}>
      <span className="cd-label">{t("Hours by source")}</span>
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
      {where.note && (
        <Fold label={t("About these hours")} className="cd-fold-quiet">
          <span className="cd-note">{where.note}</span>
        </Fold>
      )}
    </section>
  );
}

/** The time-to-beat lengths that exist ("Main story 12h · main + extras 18h · 100% 30h") and their source. */
export function Lengths({ lengths, onChoose }: { lengths: CardLengths; onChoose: (length: string) => void }) {
  const { choice } = lengths;
  return (
    <div data-testid="lengths">
      <div className="cd-legend">
        {lengths.parts.map((p) => (
          <span key={p.key} className="cd-legend-item" data-kind={p.key}>
            {p.label} <b>{p.hours_label}</b>
          </span>
        ))}
      </div>
      <span className="cd-note">{lengths.source}</span>
      <div className="cd-row" data-testid="length-choice">
        <span className="cd-row-l">{choice.label}</span>
        {choice.enabled && <SegmentedControl label={choice.label} value={choice.selected} options={choice.options.map((o) => ({ value: o.key, label: o.label }))} onChange={onChoose} />}
      </div>
      {choice.note && <span className="cd-note">{choice.note}</span>}
    </div>
  );
}

/** The sentence around the IGDB link is one translation; this marks where the link goes. */
const LINK_SLOT = "\u0000";

/** No source has a main-story time for this game (or the person typed it): one box to type the hours. With none yet it is a
 * box of its own: why (Rust's hint), the hours with Save, and the IGDB key as the way to fill every game. */
export function MainTime({ entry, onSave }: { entry: MainTimeEntry; onSave: (hours: number) => void }) {
  const { openIgdbKey } = useOverlays();
  const inputId = useId();
  const [draft, setDraft] = useState<string | null>(null);
  const shown = draft ?? (entry.hours === null ? "" : String(entry.hours));
  const hours = parseHours(shown);
  const valid = hours !== null && hours > 0 && hours <= MAX_FILL_HOURS;
  const invalid = shown.trim() !== "" && !valid;
  const save = () => {
    if (!valid || hours === entry.hours) return;
    setDraft(null);
    onSave(hours);
  };
  const empty = entry.hours === null;
  const stepper = (
    <div className="cd-stepper">
      <Input id={empty ? inputId : undefined} aria-label={entry.label} inputMode="decimal" aria-invalid={invalid || undefined} value={shown} onChange={(e) => setDraft(e.target.value)} onKeyDown={(e) => e.key === "Enter" && !e.nativeEvent.isComposing && e.keyCode !== 229 && save()} />
      {empty && (
        <span className="cd-nolen-unit" aria-hidden="true">
          {t("h")}
        </span>
      )}
      <Button size="sm" variant="secondary" disabled={!valid || hours === entry.hours} onClick={save}>
        {t("Save")}
      </Button>
    </div>
  );
  const [before, after = ""] = t("Or {} to fill in lengths for every game.", LINK_SLOT).split(LINK_SLOT);
  return (
    <div className="cd-fix" data-testid="main-time" data-empty={empty || undefined}>
      {empty ? (
        <>
          <span className="cd-fix-text">
            <b>{t("No length yet")}</b>
            {entry.hint && <span>{entry.hint}</span>}
          </span>
          <div className="cd-nolen-row">
            <label className="cd-nolen-label" htmlFor={inputId}>
              {entry.label}
            </label>
            {stepper}
          </div>
          <span className="cd-nolen-alt" data-testid="main-time-igdb">
            {before}
            <button type="button" className="st-link" onClick={openIgdbKey}>
              {t("add an IGDB key")}
            </button>
            {after}
          </span>
        </>
      ) : (
        <>
          <span className="cd-fix-text">
            <b>{entry.label}</b>
            {entry.hint && <span className="cd-note">{entry.hint}</span>}
          </span>
          {stepper}
        </>
      )}
      {invalid && (
        <p className="dg-error" role="alert">
          {t("That isn't a number of hours. Try 7.5 or 7,5.")}
        </p>
      )}
    </div>
  );
}

export function OverviewTab({ name, overview, mutations, price = null, onTab }: { name: string; overview: Overview; mutations: CardMutations; price?: DealsView | null; onTab?: (tab: string) => void }) {
  const { lengths } = overview;
  const { tv } = useDisplay();
  return (
    <div className="cd-pane">
      {price && <CardPrice view={price} />}
      <div className="cd-block">
        <Stats stats={overview.stats} lengths={lengths} achievements={tv ? null : overview.achievements} onAchievements={() => onTab?.("achievements")} />
        {overview.bar && <Bar bar={overview.bar} lengths={lengths} played={overview.stats[0]?.value} />}
        {lengths && <LengthSwitch lengths={lengths} onChoose={mutations.setLengthChoice} />}
        {overview.main_time && <MainTime entry={overview.main_time} onSave={mutations.setMainTime} />}
        {overview.sentence.length > 0 && (
          <Fold label={t("How this is worked out")} className="cd-fold-quiet">
            <Sentence parts={overview.sentence} />
            {lengths && <span className="cd-note">{lengths.source}</span>}
          </Fold>
        )}
      </div>
      {tv && overview.plan && <PlanSection plan={overview.plan} mutations={mutations} />}
      {overview.where_hours && <Where where={overview.where_hours} />}
      {tv && overview.achievements && <AchievementsSection achievements={overview.achievements} name={name} />}
    </div>
  );
}
