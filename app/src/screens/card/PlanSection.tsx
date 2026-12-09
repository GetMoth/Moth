import { useEffect, useRef, useState } from "react";
import type { PlanSection as Plan } from "../../bindings/PlanSection";
import { Button } from "../../components/Button";
import { SegmentedControl } from "../../components/SegmentedControl";
import { FinishByChips } from "../../pad/FinishByChips";
import { useDisplay } from "../../shell/display";
import { GoalRow, type GoalMutations } from "./GoalRow";
import { ReleaseChips, ReleaseChosen, ReleaseOptions } from "./ReleasePick";
import type { CardMutations } from "./useCardMutations";
import { t } from "../../i18n/t";

function FinishByDate({ value, onCommit }: { value: string | null; onCommit: (date: string) => void }) {
  const [draft, setDraftState] = useState<string | null>(null);
  const latest = useRef({ draft, value, onCommit });
  useEffect(() => {
    latest.current = { draft, value, onCommit };
  });
  const setDraft = (next: string | null) => {
    latest.current.draft = next;
    setDraftState(next);
  };
  const commit = () => {
    const { draft: next } = latest.current;
    setDraft(null);
    if (next && next !== (value ?? "")) onCommit(next);
  };
  useEffect(
    () => () => {
      const { draft: pending, value: shown, onCommit: save } = latest.current;
      if (pending && pending !== (shown ?? "")) save(pending);
    },
    [],
  );
  return (
    <input
      className="input cd-date"
      type="date"
      aria-label={t("Finish by")}
      value={draft ?? value ?? ""}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => draft !== null && commit()}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing || e.keyCode === 229) return;
        if (e.key === "Enter") commit();
      }}
    />
  );
}

/** Finish by: a date, or before a release. The card and Tonight both use it. */
export function FinishBy({ plan, mutations }: { plan: Plan; mutations: GoalMutations }) {
  const { tv } = useDisplay();
  const release = plan.release;
  const chosen = release?.chosen ?? null;
  const [picking, setPicking] = useState(() => !tv && !chosen && !plan.finish_by && (release?.options.length ?? 0) > 0);
  const pick = (id: string) => {
    setPicking(false);
    mutations.setRelease(id);
  };
  const clear = () => {
    setPicking(false);
    mutations.setDue(null);
  };
  const clearButton = plan.finish_by && (
    <Button variant="ghost" className="cd-clear" onClick={clear}>
      {t("Clear")}
    </Button>
  );
  if (tv) {
    return (
      <>
        <div className="cd-row">
          <span className="cd-row-l">{t("Finish by")}</span>
          <FinishByChips chips={plan.finish_by_chips} weeks={plan.week_choices} value={chosen ? null : plan.finish_by} onPick={mutations.setDue} extra={release ? { label: `${release.release_label}…`, date: chosen?.date_label ?? null, on: !!chosen, onPick: () => setPicking((v) => !v) } : undefined} />
          {clearButton}
        </div>
        {release && (picking || chosen) && (
          <div className="cd-row cd-rl-row">
            <span className="cd-row-l" />
            <div className="cd-rl-body">
              {picking ? <ReleaseChips release={release} onPick={pick} /> : chosen && <ReleaseChosen chosen={chosen} onSeen={mutations.releaseSeen} />}
            </div>
          </div>
        )}
      </>
    );
  }
  if (chosen && !picking) {
    return (
      <div className="cd-row cd-rl-row">
        <span className="cd-row-l">{t("Finish by")}</span>
        <div className="cd-rl-body">
          <ReleaseChosen chosen={chosen} onSeen={mutations.releaseSeen} onChange={() => setPicking(true)} onClear={clear} />
        </div>
      </div>
    );
  }
  if (!release) {
    return (
      <div className="cd-row">
        <span className="cd-row-l">{t("Finish by")}</span>
        <FinishByDate value={plan.finish_by} onCommit={mutations.setDue} />
        {clearButton}
      </div>
    );
  }
  return (
    <>
      <div className="cd-row">
        <span className="cd-row-l">{t("Finish by")}</span>
        <SegmentedControl label={t("Finish by")} className="cd-rl-seg" value={picking ? "release" : "date"} options={[{ value: "date", label: release.date_label }, { value: "release", label: release.release_label }]} onChange={(v) => setPicking(v === "release")} />
      </div>
      <div className="cd-row cd-rl-row">
        <span className="cd-row-l" />
        <div className="cd-rl-body">
          {picking ? (
            <ReleaseOptions release={release} onPick={pick} />
          ) : (
            <div className="cd-row">
              <FinishByDate value={plan.finish_by} onCommit={mutations.setDue} />
              {clearButton}
            </div>
          )}
        </div>
      </div>
    </>
  );
}

export function PlanSection({ plan, mutations }: { plan: Plan; mutations: CardMutations }) {
  return (
    <div className="cd-plan">
      <div className="cd-plan-head">
        <span>{t("In queue")}</span>
        <span data-tone={plan.tone}>{plan.status_label}</span>
      </div>
      <div className="cd-row">
        <span className="cd-row-l">{t("Slot")}</span>
        <div role="group" aria-label={t("Plan slot")} className="cd-slots">
          {plan.slots.map((s) => (
            <button key={s.label} type="button" aria-pressed={s.on} onClick={() => mutations.setPin(s.lane)}>
              {s.label}
            </button>
          ))}
        </div>
      </div>
      <GoalRow plan={plan} mutations={mutations}>
        <FinishBy plan={plan} mutations={mutations} />
      </GoalRow>
      {plan.late && (
        <div className="cd-late">
          <span>{plan.late.text}</span>
          {plan.late.can_move_to_front && (
            <Button variant="secondary" onClick={mutations.moveToFront}>
              {t("Move to the front")}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
