import { useState } from "react";
import { useApi } from "../../api";
import type { GoalFull } from "../../bindings/GoalFull";
import type { GoalsView } from "../../bindings/GoalsView";
import { Button } from "../../components/Button";
import { coverImage } from "../../components/coverImage";
import { Icon } from "../../components/Icon";
import { usePanel } from "../../components/panelContext";
import { PanelHead } from "../../components/PanelParts";
import { useUndoable } from "../../shell/useUndoable";
import { Deferred } from "../../shell/Deferred";
import { lazyNamed, openWhenLoaded } from "../../shell/lazyLoad";
import { t } from "../../i18n/t";

const GoalPicker = lazyNamed(() => import("./GoalPicker"), "GoalPicker");
const GoalSet = lazyNamed(() => import("./GoalSet"), "GoalSet");

export type GoalsProps = {
  goals: GoalsView;
  onPlay: (appid: string) => void;
  onOpen: (appid: string) => void;
  onPutFirst: (appid: string) => void;
  onStop: (appid: string) => void;
  /** The game being recorded or paused right now, if any. */
  live?: string | null;
};

function Full({ g, onPlay, onOpen, onPutFirst, onStop, onChange, live }: { g: GoalFull; onChange: (appid: string) => void } & Omit<GoalsProps, "goals">) {
  return (
    <>
      <div className="tn-goal-head">
        <button type="button" className="tn-goal-cover" aria-label={t("Open {}", g.title)} onClick={() => onOpen(g.appid)}>
          <span style={{ backgroundImage: coverImage(g.title, g.appid) }} />
        </button>
        <span className="tn-goal-title">
          <b>{g.title}</b>
          <span>{g.subtitle}</span>
        </span>
        {live === g.appid ? (
          <span className="tn-goal-live">{t("Recording")}</span>
        ) : (
          <Button variant={live ? "secondary" : "primary"} icon="play" onClick={() => onPlay(g.appid)}>
            {t("Play now")}
          </Button>
        )}
      </div>
      <div className="tn-goal-big">
        {g.stats.map((s) => (
          <div key={s.label} data-tone={s.tone}>
            <b>{s.value}</b>
            <span>{s.label}</span>
          </div>
        ))}
      </div>
      {g.need_note && <p className="tn-goal-sub">{g.need_note}</p>}
      <div className="tn-race">
        <div className="tn-race-track" role="img" aria-label={t("{} percent done", Math.round(g.fraction * 100))}>
          <span className="tn-race-done" style={{ width: `${g.fraction * 100}%` }} />
          {[25, 50, 75].map((tick) => (
            <span key={tick} className="tn-race-tick" style={{ insetInlineStart: `${tick}%` }} aria-hidden="true" />
          ))}
          {g.pace_mark !== null && <span className="tn-race-pace" style={{ insetInlineStart: `${g.pace_mark * 100}%` }} title={t("Where you'll be at your pace")} />}
          <span className="tn-race-out" aria-hidden="true">
            <Icon name="flag-checkered" size={14} />
          </span>
        </div>
        <div className="tn-race-legend">
          {g.legend.map((l) => (
            <span key={l}>{l}</span>
          ))}
          {g.live_note && <span className="tn-race-live">{g.live_note}</span>}
        </div>
      </div>
      <p className="tn-goal-say" data-tone={g.say.tone}>
        <b>{g.say.lead}</b> {g.say.rest}
      </p>
      {g.weeks.length > 0 && (
        <div>
          <div className="tn-weeks" style={{ gridTemplateColumns: `repeat(${g.weeks.length}, minmax(0, 1fr))` }}>
            {g.weeks.map((w, i) => (
              <div key={i}>
                <i data-now={w.now || undefined} style={{ height: `${Math.round(w.height * 100)}%` }} />
                {g.need_line !== null && <u style={{ bottom: `${Math.round(g.need_line * 100)}%` }} />}
              </div>
            ))}
          </div>
          <div className="tn-weeks-lbl" style={{ gridTemplateColumns: `repeat(${g.weeks.length}, minmax(0, 1fr))` }}>
            {g.weeks.map((w, i) => (
              <span key={i}>{w.label}</span>
            ))}
          </div>
          <p className="tn-goal-sub">{g.weeks_note}</p>
        </div>
      )}
      <div className="tn-goal-acts">
        {!g.first_in_queue && (
          <Button variant="secondary" icon="list-plus" onClick={() => onPutFirst(g.appid)}>
            {t("Put it first in the queue")}
          </Button>
        )}
        <Button variant="ghost" icon="sliders-horizontal" onClick={() => onChange(g.appid)}>
          {t("Change goal")}
        </Button>
        <span className="tn-goal-spacer" />
        <Button variant="ghost" onClick={() => onStop(g.appid)}>
          {t("Remove goal")}
        </Button>
      </div>
    </>
  );
}

export function Goals({ goals, onPlay, onOpen, onPutFirst, onStop, live }: GoalsProps) {
  const panel = usePanel("tn_goals", "m");
  const [picking, setPicking] = useState(false);
  const [setting, setSetting] = useState<string | null>(null);
  const api = useApi();
  const undoable = useUndoable();
  const any = !!goals.full || goals.others.length > 0;
  return (
    <section aria-label={t("Finish before a release")} className="tn-section pn tn-goals-panel" {...panel?.props}>
      <PanelHead panel={panel} title={t("Finish before a release")}>
        {any && !setting && (
          <Button variant="ghost" icon="flag-banner" className="tn-goal-add" onClick={() => openWhenLoaded([GoalPicker, GoalSet], () => setPicking(true))}>
            {t("Add a goal")}
          </Button>
        )}
      </PanelHead>
      {setting && (
        <Deferred>
          <GoalSet key={setting} appid={setting} onClose={() => setSetting(null)} />
        </Deferred>
      )}
      {!any && !setting && (
        <div className="tn-goal-none">
          <p>{t("Pick a game and a date or a release. Moth shows the hours a week needed and whether you're on pace.")}</p>
          <Button variant="secondary" icon="flag-banner" onClick={() => openWhenLoaded([GoalPicker, GoalSet], () => setPicking(true))}>
            {t("Set a goal")}
          </Button>
        </div>
      )}
      {goals.full && goals.full.appid !== setting && <Full g={goals.full} onPlay={onPlay} onOpen={onOpen} onPutFirst={onPutFirst} onStop={onStop} onChange={(appid) => openWhenLoaded([GoalSet], () => setSetting(appid))} live={live} />}
      {picking && (
        <Deferred>
          <GoalPicker item={null} onClose={() => setPicking(false)} onPick={(appids, release) => (release ? void undoable(() => api.setGoalBefore(appids, release)) : appids[0] && setSetting(appids[0]))} />
        </Deferred>
      )}
      {goals.others.length > 0 && (
        <div className="tn-goal-others">
          <h3 className="tn-goal-others-h">{t("Other goals")}</h3>
          {goals.others.map((r) => (
            <button key={r.appid} type="button" className="tn-goal-row" data-tone={r.tone} onClick={() => onOpen(r.appid)}>
              <span className="tn-goal-row-cv" style={{ backgroundImage: coverImage(r.name, r.appid, 240) }} />
              <span className="tn-goal-row-t">
                <b>{r.name}</b>
                <span>{r.line}</span>
              </span>
              <span className="tn-goal-row-bar" aria-hidden="true">
                <i style={{ width: `${r.fraction * 100}%` }} />
              </span>
            </button>
          ))}
        </div>
      )}
    </section>
  );
}
