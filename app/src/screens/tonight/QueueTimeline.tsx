import type { TimeBasis } from "../../bindings/TimeBasis";
import { TimeSource } from "../../components/TimeSource";
import { useId, useRef, useState } from "react";
import type { BarView } from "../../bindings/BarView";
import type { DeadlineFlag } from "../../bindings/DeadlineFlag";
import type { PlanView } from "../../bindings/PlanView";
import type { UpNextItem } from "../../bindings/UpNextItem";
import type { UpNextView } from "../../bindings/UpNextView";
import { Button } from "../../components/Button";
import { coverImage } from "../../components/coverImage";
import { Icon } from "../../components/Icon";
import { useFlipList } from "../../components/useFlipList";
import { t, tp } from "../../i18n/t";
import { usePanel } from "../../components/panelContext";
import { PanelBar, PanelHead } from "../../components/PanelParts";
import { PaceSlider } from "./Pace";
import { usePacePreview } from "./usePacePreview";
import { Stepper } from "./Plan";
import { NoLengthStrip } from "./NoLength";
import { moveProps } from "./moveProps";
import { AddToQueueDialog } from "./AddToQueueDialog";
import type { QueueActions } from "./UpNext";
import { useQueueDrag, type QueueDrag } from "./useQueueDrag";

const SHOWN = 5;
const INSIDE = 0.15;
const pct = (f: number) => `${(Math.max(0, Math.min(1, f)) * 100).toFixed(2)}%`;

type Slot = { bar: BarView; after: BarView | null; flags: DeadlineFlag[] };

function slotsOf(plan: PlanView): Map<string, Slot> {
  const out = new Map<string, Slot>();
  for (const lane of plan.lane_rows) {
    const bars = [...lane.bars].sort((a, b) => a.start_at - b.start_at);
    bars.forEach((bar, i) => out.set(bar.appid, { bar, after: bars[i - 1] ?? null, flags: lane.deadlines.filter((d) => d.appid === bar.appid) }));
  }
  return out;
}

function slotLine(item: UpNextItem, slot: Slot | undefined, todayAt: number): string {
  if (item.live || item.elsewhere) return t("Playing now");
  if (!slot) return item.line;
  if (slot.after) return t("{} · after {}", slot.bar.start_label, slot.after.name);
  return slot.bar.start_at <= todayAt + 0.002 ? t("Ready to play") : t("Starts {}", slot.bar.start_label);
}

function Track({ slot, plan, near, meta, basis }: { slot: Slot | undefined; plan: PlanView; near: boolean; meta: string; basis?: TimeBasis | null }) {
  const bar = slot?.bar;
  const from = bar ? Math.max(0, bar.start_at) : 0;
  const width = bar ? Math.max(0.006, Math.min(bar.end_at, 1) - from) : 0;
  const inside = width >= INSIDE;
  const end = from + width;
  return (
    <div className="tn-q-track" role={bar ? "img" : undefined} aria-label={bar?.tip} title={bar?.tip}>
      {plan.ticks.map((tick) => (
        <span key={`${tick.label}@${tick.at}`} className="tn-q-tick" style={{ insetInlineStart: pct(tick.at) }} />
      ))}
      {bar && (
        <span className="tn-q-bar" data-live={bar.live} data-near={near} data-late={bar.late} style={{ insetInlineStart: pct(from), width: `calc(${pct(width)} - 4px)` }}>
          {inside && <span>{meta}</span>}
        </span>
      )}
      {bar && !inside && (
        <span className="tn-q-out" data-live={bar.live} data-near={near} style={end < 0.8 ? { insetInlineStart: `calc(${pct(end)} + 2px)` } : { insetInlineEnd: `calc(${pct(1 - from)} + 6px)` }}>
          {meta}
          {basis && <TimeSource basis={basis} />}
        </span>
      )}
      {slot?.flags.map((f) => (
        <span key={f.appid} className="tn-q-flag" data-late={f.late} title={f.tip} style={{ insetInlineStart: pct(f.at) }}>
          <Icon name="flag" fill />
        </span>
      ))}
      <span className="tn-q-today" style={{ insetInlineStart: pct(plan.today_at) }} />
    </div>
  );
}

type RowProps = { item: UpNextItem; index: number; last: boolean; slot: Slot | undefined; plan: PlanView; near: boolean; hover: boolean; edit: boolean; carried: boolean; drag: QueueDrag; actions: QueueActions };

function Moves({ item, index, last, actions }: Pick<RowProps, "item" | "index" | "last" | "actions">) {
  return (
    <>
      <Button variant="ghost" iconOnly icon="arrow-up" aria-label={t("Move {} earlier", item.name)} title={t("Move earlier")} {...moveProps(index === 0, () => actions.onMove(item.appid, index - 1, "earlier"))} />
      <Button variant="ghost" iconOnly icon="arrow-down" aria-label={t("Move {} later", item.name)} title={t("Move later")} {...moveProps(last, () => actions.onMove(item.appid, index + 1, "later"))} />
    </>
  );
}

function Row({ item, index, last, slot, plan, near, hover, edit, carried, drag, actions }: RowProps) {
  const line = drag.insertion(item.appid, index);
  const bar = slot?.bar;
  return (
    <div role="listitem" className="tn-q-row m-row" data-flip={item.appid} data-live={item.live} data-dragging={drag.dragging === item.appid} data-carried={carried || undefined} data-edit={edit || undefined} {...drag.handlers(item.appid, index)}>
      {line && <span className="tn-q-insert" data-side={line} aria-hidden="true" />}
      <span className="tn-q-n">{item.position}</span>
      <span className="tn-q-grip" aria-hidden="true">
        <Icon name="dots-six-vertical" size={20} />
      </span>
      <span className="tn-q-game">
        <button type="button" className="tn-q-cover" aria-label={t("Open {}", item.name)} tabIndex={-1} onClick={() => actions.onOpen(item.appid)} style={{ backgroundImage: coverImage(item.name, item.appid, 240) }} />
        <span className="tn-q-text">
          <button type="button" className="tn-q-name" title={item.name} onClick={() => actions.onOpen(item.appid)}>
            {item.name}
          </button>
          <span className="tn-q-slot">
            <span className="tn-q-when">{slotLine(item, slot, plan.today_at)}</span>
            {item.install_note && <span className="tn-q-note">{item.install_note}</span>}
            {item.goal_flag && <span className="tn-q-note tn-goal-flag">{item.goal_flag}</span>}
          </span>
        </span>
      </span>
      <Track slot={slot} plan={plan} near={near} meta={item.meta} basis={item.basis} />
      <span className="tn-q-done" data-late={bar?.late || undefined}>
        {bar ? bar.end_label : item.meta}
      </span>
      <div className="tn-q-acts">
        {hover && !edit && (
          <span className="tn-q-hover m-reveal">
            <Moves item={item} index={index} last={last} actions={actions} />
            <Button variant="ghost" iconOnly icon="play" aria-label={t("Play {}", item.name)} title={t("Play")} onClick={() => actions.onPlay(item.appid)} />
            <Button variant="ghost" iconOnly icon="x" aria-label={t("Remove {} from queue", item.name)} title={t("Remove")} onClick={() => actions.onRemove(item.appid)} />
          </span>
        )}
        {edit && (
          <>
            <Moves item={item} index={index} last={last} actions={actions} />
            <Button variant="ghost" iconOnly icon="x" aria-label={t("Remove {} from queue", item.name)} title={t("Remove")} onClick={() => actions.onRemove(item.appid)} />
          </>
        )}
        <Button variant="ghost" iconOnly icon="dots-three" aria-label={t("More for {}", item.name)} title={t("Pin to a slot, set a goal, remove")} onClick={() => actions.onOpen(item.appid)} />
      </div>
    </div>
  );
}

function Ticks({ plan }: { plan: PlanView }) {
  const labels = plan.ticks.filter((tick) => tick.at - plan.today_at > 0.09 && tick.at < 0.9);
  return (
    <div className="tn-q-head" aria-hidden="true">
      <span />
      <span />
      <span />
      <span className="tn-q-ticks">
        {labels.map((tick) => (
          <span key={`${tick.label}@${tick.at}`} className="tn-q-label" data-end={tick.at > 0.7 || undefined} style={{ insetInlineStart: pct(tick.at) }}>
            {tick.label}
          </span>
        ))}
        <span className="tn-q-label" data-today="true" style={{ insetInlineStart: pct(plan.today_at) }}>
          {t("Today")}
        </span>
      </span>
      <span className="tn-q-done">{t("Done")}</span>
      <span />
    </div>
  );
}

export type QueueTimelineProps = QueueActions & {
  view: UpNextView;
  plan: PlanView;
  hover: boolean;
  carrying?: string | null;
  onLibrary: () => void;
  onLanes: (n: number) => void;
  onGoal: (hours: number) => unknown;
  onPreview: (hours: number, lanes: number) => Promise<PlanView>;
};

export function QueueTimeline({ view, plan: saved, hover, carrying = null, onLibrary, onLanes, onGoal, onPreview, ...actions }: QueueTimelineProps) {
  const pace = usePacePreview(saved, onPreview, onGoal);
  const plan = pace.plan;
  const panel = usePanel("tn_up", "l");
  const listRef = useRef<HTMLDivElement>(null);
  useFlipList(listRef);
  const [edit, setEdit] = useState(false);
  const [planOpen, setPlanOpen] = useState(false);
  const [all, setAll] = useState(false);
  const [adding, setAdding] = useState(false);
  const planId = useId();
  const drag = useQueueDrag(
    view.items.map((i) => i.appid),
    (appid, to) => actions.onMove(appid, to, "drag"),
  );
  const slots = slotsOf(plan);
  const planned = plan.games_planned > 0;
  const folded = !all && !panel?.more && view.items.length > SHOWN;
  const rows = folded ? view.items.slice(0, SHOWN) : view.items;
  return (
    <section aria-label={t("Queue")} data-section="up-next" className="tn-section pn tn-up" data-fixed="true" {...panel?.props}>
      <PanelHead panel={panel} title={t("Queue")} />
      <PanelBar
        actions={
          <>
            {planned && (
              <Button variant="ghost" icon="sliders-horizontal" aria-expanded={planOpen} aria-controls={planId} onClick={() => setPlanOpen((o) => !o)}>
                {t("Pace")}
              </Button>
            )}
            {!hover && (
              <Button variant="secondary" icon={edit ? "check" : "arrows-down-up"} aria-pressed={edit} onClick={() => setEdit((e) => !e)}>
                {edit ? t("Done") : t("Reorder")}
              </Button>
            )}
            {actions.onAdd && (
              <Button variant="secondary" icon="plus" onClick={() => setAdding(true)}>
                {t("Add game")}
              </Button>
            )}
            <Button variant="ghost" onClick={onLibrary}>
              {t("Add from Library")}
              <Icon name="arrow-right" />
            </Button>
          </>
        }
      >
        <span>{planned ? plan.done_line : view.summary}</span>
      </PanelBar>
      {planned && planOpen && (
        <div id={planId} className="tn-q-plan">
          <PaceSlider plan={plan} pace={pace} />
          <Stepper lanes={plan.lanes} onChange={onLanes} />
          <span className="tn-q-plan-note">{plan.note}</span>
        </div>
      )}
      {plan.late_count > 0 && plan.late_label && (
        <p className="tn-q-alert" data-late="true">
          <Icon name="flag" fill />
          {plan.late_label}
        </p>
      )}
      {plan.reality && (
        <p className="tn-q-alert" data-testid="plan-reality">
          <span>{plan.reality.text}</span>
          <Button size="sm" variant="ghost" onClick={() => void onGoal(plan.reality?.hours ?? 0)}>
            {plan.reality.action}
          </Button>
        </p>
      )}
      {plan.no_length && <NoLengthStrip text={plan.no_length} />}
      {view.items.length > 0 && (
        <div className="tn-q" data-planned={planned}>
          <div className="tn-q-grid">
            {planned && <Ticks plan={plan} />}
            <div role="list" className="tn-q-list" ref={listRef}>
              {rows.map((item, i) => (
                <Row key={item.appid} item={item} index={i} last={i === view.items.length - 1} slot={slots.get(item.appid)} plan={plan} near={i <= plan.lanes} hover={hover} edit={edit} carried={carrying === item.appid} drag={drag} actions={actions} />
              ))}
            </div>
          </div>
        </div>
      )}
      {view.items.length > SHOWN && !panel?.more && (
        <Button variant="ghost" icon={folded ? "caret-down" : "caret-up"} className="tn-q-more" aria-expanded={!folded} onClick={() => setAll((a) => !a)}>
          {folded ? tp(view.items.length - SHOWN, "Show {} more", "Show {} more") : t("Show fewer")}
        </Button>
      )}
      {adding && actions.onAdd && (
        <AddToQueueDialog
          queued={new Set(view.items.map((i) => i.appid))}
          onPick={(appid) => {
            setAdding(false);
            actions.onAdd?.(appid);
          }}
          onClose={() => setAdding(false)}
        />
      )}
    </section>
  );
}
