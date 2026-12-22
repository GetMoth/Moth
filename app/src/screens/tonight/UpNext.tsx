import { TimeSource } from "../../components/TimeSource";
import { useRef, useState } from "react";
import type { UpNextItem } from "../../bindings/UpNextItem";
import type { UpNextView } from "../../bindings/UpNextView";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useFlipList } from "../../components/useFlipList";
import { usePanel } from "../../components/panelContext";
import { PanelGrip, PanelTitle } from "../../components/PanelParts";
import { useStops } from "../../pad/useStops";
import { CoverButton } from "./CoverButton";
import { AddToQueueDialog } from "./AddToQueueDialog";
import { moveProps } from "./moveProps";
import { useQueueDrag, type QueueDrag } from "./useQueueDrag";
import { t } from "../../i18n/t";

const GLOW = (a: number) => `color-mix(in srgb,var(--color-accent) ${a}%,transparent)`;

function coverLook(item: UpNextItem): { filter: string; ring: string } {
  const quiet = item.live ? 0 : item.days_quiet;
  const filter = item.played_hours === 0 && !item.wishlist ? "brightness(.5) saturate(.4)" : `brightness(${Math.max(0.35, 1 - (quiet ?? 0) / 70).toFixed(2)})`;
  if (item.live) return { filter, ring: `0 0 0 1px ${GLOW(60)},0 0 16px -4px ${GLOW(70)}` };
  if (quiet != null && quiet <= 1) return { filter, ring: "0 0 0 1px color-mix(in srgb,var(--cover-glow, var(--c-violet)) 60%,transparent),0 0 14px -4px color-mix(in srgb,var(--cover-glow, var(--c-violet)) 60%,transparent)" };
  return { filter, ring: "none" };
}

export type QueueActions = {
  onOpen: (appid: string) => void;
  onPlay: (appid: string) => void;
  onMove: (appid: string, toIndex: number, how: "drag" | "earlier" | "later") => void;
  onRemove: (appid: string) => void;
  onAdd?: (appid: string) => void;
};

type CardProps = { item: UpNextItem; index: number; last: boolean; hover: boolean; edit: boolean; carried: boolean; drag: QueueDrag; actions: QueueActions };

function ReorderRow({ item, index, last, actions }: Pick<CardProps, "item" | "index" | "last" | "actions">) {
  const { skip } = useStops();
  return (
    <div className="tn-reorder" {...skip}>
      <Button variant="secondary" iconOnly icon="arrow-left" aria-label={t("Move {} earlier", item.name)} {...moveProps(index === 0, () => actions.onMove(item.appid, index - 1, "earlier"))} />
      <Button variant="secondary" iconOnly icon="arrow-right" aria-label={t("Move {} later", item.name)} {...moveProps(last, () => actions.onMove(item.appid, index + 1, "later"))} />
      <Button variant="ghost" iconOnly icon="x" aria-label={t("Remove {} from queue", item.name)} onClick={() => actions.onRemove(item.appid)} />
    </div>
  );
}

function HoverControls({ item, index, last, actions }: Pick<CardProps, "item" | "index" | "last" | "actions">) {
  const { skip } = useStops();
  return (
    <div className="tn-hover m-reveal" {...skip}>
      <Button variant="ghost" iconOnly size="xs" icon="arrow-left" aria-label={t("Move {} earlier", item.name)} title={t("Move earlier")} {...moveProps(index === 0, () => actions.onMove(item.appid, index - 1, "earlier"))} />
      <Button variant="ghost" iconOnly size="xs" icon="arrow-right" aria-label={t("Move {} later", item.name)} title={t("Move later")} {...moveProps(last, () => actions.onMove(item.appid, index + 1, "later"))} />
      <Button variant="ghost" iconOnly size="xs" icon="x" aria-label={t("Remove {} from queue", item.name)} title={t("Remove")} onClick={() => actions.onRemove(item.appid)} />
    </div>
  );
}

function QueueCard({ item, index, last, hover, edit, carried, drag, actions }: CardProps) {
  const { stop, skip } = useStops();
  const { filter, ring } = coverLook(item);
  const line = drag.insertion(item.appid, index);
  return (
    <div role="listitem" className="tn-card m-row" data-flip={item.appid} data-dragging={drag.dragging === item.appid} data-carried={carried || undefined} {...drag.handlers(item.appid, index)}>
      {line && <span className="tn-insert" data-side={line} aria-hidden="true" />}
      <div className="tn-card-cover">
        <CoverButton name={item.name} appid={item.appid} filter={filter} ring={ring} className="tn-card-btn" onClick={() => actions.onOpen(item.appid)} attrs={stop("up", item.appid)} />
        <span className="tn-chip">
          <Icon name="dots-six-vertical" size={14} />
          {item.position}
        </span>
        {hover && <HoverControls item={item} index={index} last={last} actions={actions} />}
        <Button variant="secondary" iconOnly icon="play" className="tn-card-play m-reveal" {...skip} aria-label={t("Play {}", item.name)} title={t("Play")} onClick={() => actions.onPlay(item.appid)} />
        <span className="tn-card-track">
          <span className="tn-card-fill" data-live={item.live} style={{ width: `${Math.min(100, Math.round(item.progress * 100))}%` }} />
        </span>
      </div>
      {edit && <ReorderRow item={item} index={index} last={last} actions={actions} />}
      <div className="tn-card-text">
        <span className="tn-card-name">{item.name}</span>
        <span className="tn-card-meta" title={item.line}>
          {item.meta}
        </span>
        {item.basis && <TimeSource basis={item.basis} />}
        {item.install_note && <span className="tn-card-note">{item.install_note}</span>}
        {item.goal_flag && <span className="tn-card-note tn-goal-flag">{item.goal_flag}</span>}
      </div>
    </div>
  );
}

export type UpNextProps = QueueActions & { view: UpNextView; wide: boolean; hover: boolean; onLibrary: () => void; carrying?: string | null };

export function UpNext({ view, wide, hover, onLibrary, carrying = null, ...actions }: UpNextProps) {
  const panel = usePanel("tn_up", "l");
  const gridRef = useRef<HTMLDivElement>(null);
  useFlipList(gridRef);
  const [edit, setEdit] = useState(false);
  const [adding, setAdding] = useState(false);
  const { skip } = useStops();
  const drag = useQueueDrag(
    view.items.map((i) => i.appid),
    (appid, to) => actions.onMove(appid, to, "drag"),
  );
  const tv = typeof document !== "undefined" && document.documentElement.dataset.tv === "1";
  const hint = tv ? t("Select a cover, then move it earlier or later.") : wide ? t("Drag covers to set the order, or tap Reorder.") : t("Tap Reorder to change the order.");
  return (
    <section aria-label={t("Queue")} data-section="up-next" className="tn-section pn" {...panel?.props}>
      <div className="tn-section-head">
        <PanelGrip panel={panel} title={t("Queue")} />
        <div className="tn-section-title">
          <PanelTitle panel={panel} title={t("Queue")} />
          <span className="tn-sub">{view.summary}</span>
          <span className="tn-hint">
            <Icon name="hand-grabbing" size={16} />
            {hint}
          </span>
        </div>
        <div className="tn-row-gap">
          <Button variant="secondary" icon={edit ? "check" : "arrows-left-right"} aria-pressed={edit} {...skip} onClick={() => setEdit((e) => !e)}>
            {edit ? t("Done") : t("Reorder")}
          </Button>
          {actions.onAdd && (
            <Button variant="secondary" icon="plus" {...skip} onClick={() => setAdding(true)}>
              {t("Add game")}
            </Button>
          )}
          <Button variant="ghost" onClick={onLibrary}>
            {t("Add from Library")}
            <Icon name="arrow-right" />
          </Button>
        </div>
      </div>
      <div role="list" className="tn-strip">
        <div className="tn-strip-grid" ref={gridRef}>
          {view.items.map((item, i) => (
            <QueueCard key={item.appid} item={item} index={i} last={i === view.items.length - 1} hover={hover} edit={edit} carried={carrying === item.appid} drag={drag} actions={actions} />
          ))}
        </div>
      </div>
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
