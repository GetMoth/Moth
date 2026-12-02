import { useState, type ReactNode } from "react";
import type { PlanSection as Plan } from "../../bindings/PlanSection";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { SegmentedControl } from "../../components/SegmentedControl";
import { useShell } from "../../shell/context";
import { useDisplay } from "../../shell/display";
import type { CardMutations } from "./useCardMutations";
import { t } from "../../i18n/t";

export type GoalMutations = Pick<CardMutations, "setDue" | "setGoal" | "setRelease" | "releaseSeen">;

/** A goal's choices: the date / release picker (`children`), then how and how far. The card and Tonight both use it. */
export function GoalSetup({ plan, mutations, onDone, children }: { plan: Plan; mutations: GoalMutations; onDone: () => void; children: ReactNode }) {
  const { modes, lengths } = plan.goal;
  const mode = modes.find((m) => m.on)?.key ?? "finish_run";
  const length = lengths.find((l) => l.on)?.key ?? "main";
  return (
    <div className="gl-setup">
      {children}
      <div className="cd-row">
        <span className="cd-row-l">{t("How")}</span>
        <SegmentedControl label={t("How")} value={mode} options={modes.map((m) => ({ value: m.key, label: m.label }))} onChange={(v) => mutations.setGoal(v, length)} />
      </div>
      {lengths.length > 0 && (
        <div className="cd-row">
          <span className="cd-row-l">{t("How far")}</span>
          <SegmentedControl label={t("How far")} value={length} options={lengths.map((l) => ({ value: l.key, label: l.label }))} onChange={(v) => mutations.setGoal(mode, v)} />
        </div>
      )}
      <div className="gl-acts">
        <Button
          variant="secondary"
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => {
            if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
            onDone();
          }}
        >
          {t("Done")}
        </Button>
      </div>
    </div>
  );
}

/** The card's Goal row. `children` is the date / release picker, shown while the goal is being set or changed. */
export function GoalRow({ plan, mutations, children }: { plan: Plan; mutations: CardMutations; children: ReactNode }) {
  const { tv } = useDisplay();
  const shell = useShell();
  const [open, setOpen] = useState(tv || !!plan.release?.chosen?.moved);
  const { active } = plan.goal;
  const setup = (
    <GoalSetup key="setup" plan={plan} mutations={mutations} onDone={() => setOpen(false)}>
      {children}
    </GoalSetup>
  );
  if (!active) {
    return open ? (
      <div className="gl">
        <div className="cd-row">
          <span className="cd-row-l">{t("Goal")}</span>
          <span className="gl-hint">{t("Finish by a date, or before a release")}</span>
        </div>
        {setup}
      </div>
    ) : (
      <div className="cd-row gl">
        <span className="cd-row-l">{t("Goal")}</span>
        <Button variant="secondary" icon="flag-banner" onClick={() => setOpen(true)}>
          {t("Set a goal")}
        </Button>
        <span className="gl-hint">{t("Finish by a date, or before a release")}</span>
      </div>
    );
  }
  return (
    <div className="gl">
      <div className="cd-row gl-top">
        <span className="cd-row-l">{t("Goal")}</span>
        <span className="gl-what">
          <b>{active.mode_label}</b>
          {active.by_label && (
            <>
              {" "}
              {t("by")} <b>{active.by_label}</b>
            </>
          )}
        </span>
        <Button variant="ghost" icon="sliders-horizontal" onClick={() => setOpen((v) => !v)}>
          {t("Change")}
        </Button>
        <Button variant="ghost" className="cd-clear" onClick={() => mutations.setDue(null)}>
          {t("Clear")}
        </Button>
      </div>
      {active.stats.length > 0 && (
        <div className="gl-body">
          <div className="gl-bar" style={{ ["--p" as string]: `${Math.round(active.fraction * 100)}%` }}>
            <span className="gl-fill" />
            {[0.25, 0.5, 0.75].map((at) => (
              <u key={at} style={{ insetInlineStart: `${at * 100}%` }} />
            ))}
            <span className="gl-end">
              <Icon name="flag-checkered" size={14} />
            </span>
          </div>
          <div className="gl-nums">
            {active.stats.map((s) => (
              <span key={s.label}>
                <b>{s.value}</b> {s.label}
              </span>
            ))}
          </div>
          <p className="gl-say" data-tone={active.tone}>
            {active.verdict}
          </p>
        </div>
      )}
      <Button variant="ghost" icon="arrow-right" className="gl-open" onClick={() => shell.go("tonight")}>
        {active.open_label}
      </Button>
      {open && setup}
    </div>
  );
}
