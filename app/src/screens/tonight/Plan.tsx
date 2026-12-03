import type { BarView } from "../../bindings/BarView";
import type { LaneView } from "../../bindings/LaneView";
import type { PlanView } from "../../bindings/PlanView";
import { Button } from "../../components/Button";
import { coverImage } from "../../components/coverImage";
import { Icon } from "../../components/Icon";
import { usePanel } from "../../components/panelContext";
import { PanelGrip, PanelTitle } from "../../components/PanelParts";
import { t } from "../../i18n/t";

const LANE_COLOURS = ["var(--k-3b2f6b, #3b2f6b)", "var(--k-2c4a52, #2c4a52)", "var(--k-4a2c46, #4a2c46)", "var(--k-2e3a5c, #2e3a5c)"];
const LIVE_BG = "linear-gradient(90deg,rgba(255,179,71,.32),rgba(255,179,71,.12))";
const pct = (f: number) => `${(f * 100).toFixed(2)}%`;

function barRing(bar: BarView): string {
  if (bar.late) return "inset 0 0 0 2px #e38fa0";
  if (bar.live) return "inset 0 0 0 1px rgba(255,179,71,.7),0 0 18px -4px rgba(255,179,71,.6)";
  return "inset 0 0 0 1px rgba(238,234,247,.1)";
}

function Bar({ bar, onOpen }: { bar: BarView; onOpen: (appid: string) => void }) {
  const width = Math.max(0.004, Math.min(bar.end_at - bar.start_at, 1 - bar.start_at));
  return (
    <button
      type="button"
      className="tn-bar-item"
      title={bar.tip}
      aria-label={bar.tip}
      onClick={() => onOpen(bar.appid)}
      style={{ insetInlineStart: pct(bar.start_at), width: pct(width), background: bar.live ? LIVE_BG : LANE_COLOURS[bar.order % LANE_COLOURS.length], boxShadow: barRing(bar) }}
    >
      <span className="tn-bar-cover" style={{ backgroundImage: coverImage(bar.name, bar.appid, 240) }} />
      <span className="tn-bar-text">
        <span className="tn-bar-name">{bar.name}</span>
        <span className="tn-bar-sub" data-live={bar.live}>
          {bar.sub}
        </span>
      </span>
    </button>
  );
}

function Lane({ lane, onOpen }: { lane: LaneView; onOpen: (appid: string) => void }) {
  return (
    <div className="tn-lane">
      <span className="tn-lane-label">{lane.label}</span>
      <div className="tn-track">
        {lane.deadlines.map((d) => (
          <span key={d.appid} className="tn-flag" title={d.tip} data-late={d.late} style={{ insetInlineStart: pct(d.at) }}>
            <Icon name="flag" fill />
          </span>
        ))}
        {lane.bars.map((b) => (
          <Bar key={b.appid} bar={b} onOpen={onOpen} />
        ))}
      </div>
    </div>
  );
}

export function Timeline({ plan, onOpen }: { plan: PlanView; onOpen: (appid: string) => void }) {
  return (
    <div className="tn-timeline">
      <div className="tn-ticks">
        <span className="tn-tick" data-today="true" style={{ insetInlineStart: pct(plan.today_at) }}>
          {t("Today")}
        </span>
        {plan.ticks.map((tick) => (
          <span key={`${tick.label}@${tick.at}`} className="tn-tick" style={{ insetInlineStart: pct(tick.at) }}>
            {tick.label}
          </span>
        ))}
      </div>
      <div className="tn-lanes">
        <div className="tn-today" aria-hidden="true" style={{ insetInlineStart: `calc(56px + (100% - 56px) * ${plan.today_at.toFixed(4)})` }} />
        {plan.lane_rows.map((lane) => (
          <Lane key={lane.label} lane={lane} onOpen={onOpen} />
        ))}
      </div>
      <div className="tn-plan-foot">
        <span>{plan.footer}</span>
        <span>{t("Order follows the queue. Open a game to pin it to a slot or set a goal.")}</span>
      </div>
      {plan.no_length && (
        <div className="tn-plan-foot" role="status">
          <span>{plan.no_length}</span>
        </div>
      )}
    </div>
  );
}

export function Stepper({ lanes, onChange }: { lanes: number; onChange: (n: number) => void }) {
  return (
    <div role="group" aria-label={t("Games at once")} className="tn-stepper">
      <span className="tn-stepper-label">{t("Games at once")}</span>
      <Button variant="ghost" iconOnly size="sm" icon="minus" aria-label={t("Fewer games at once")} disabled={lanes <= 1} onClick={() => onChange(lanes - 1)} />
      <span className="tn-stepper-value" aria-live="polite">
        {lanes}
      </span>
      <Button variant="ghost" iconOnly size="sm" icon="plus" aria-label={t("More games at once")} disabled={lanes >= 4} onClick={() => onChange(lanes + 1)} />
    </div>
  );
}

export type PlanProps = { plan: PlanView; onLanes: (n: number) => void; onOpen: (appid: string) => void; onGoal?: (hours: number) => void };

export function Plan({ plan, onLanes, onOpen, onGoal }: PlanProps) {
  const panel = usePanel("tn_plan", "l");
  if (plan.games_planned === 0) return null;
  return (
    <section aria-label={t("Hours a week")} className="tn-section pn" {...panel?.props}>
      <div className="tn-section-head tn-plan-head">
        <PanelGrip panel={panel} title={t("Hours a week")} />
        <div className="tn-section-title tn-tight">
          <PanelTitle panel={panel} title={t("Hours a week")} />
          <p className="tn-plan-note">{plan.note}</p>
          {plan.reality && (
            <p className="tn-plan-note tn-plan-reality" data-testid="plan-reality">
              {plan.reality.text}{" "}
              {onGoal && (
                <Button size="sm" variant="ghost" onClick={() => onGoal(plan.reality?.hours ?? 0)}>
                  {plan.reality.action}
                </Button>
              )}
            </p>
          )}
        </div>
        <div className="tn-row-gap tn-center">
          <Stepper lanes={plan.lanes} onChange={onLanes} />
          <span className="tn-pill">
            <Icon name="flag-checkered" />
            {t("Done in {}", plan.duration_label)}
          </span>
          {plan.late_count > 0 && plan.late_label && (
            <span className="tn-pill" data-late="true">
              <Icon name="flag" fill />
              {plan.late_label}
            </span>
          )}
        </div>
      </div>
      <Timeline plan={plan} onOpen={onOpen} />
    </section>
  );
}
