import { useEffect, useRef, useState } from "react";
import { useSingleFlight } from "../../shell/useSingleFlight";
import type { DayLog } from "../../bindings/DayLog";
import type { SessionItem } from "../../bindings/SessionItem";
import type { WeekColumn } from "../../bindings/WeekColumn";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { Art } from "./Art";
import { SessionLabels } from "../card/SessionLabels";
import type { Change, Pending } from "./SessionDialogs";
import { Deferred } from "../../shell/Deferred";
import { lazyNamed, openWhenLoaded } from "../../shell/lazyLoad";
import { t, tp } from "../../i18n/t";

const SessionDialog = lazyNamed(() => import("./SessionDialogs"), "SessionDialog");

export type TimelineProps = { days: DayLog[]; empty: string | null; change: Change; onOpen: (appid: string) => void; columns?: ReadonlyArray<WeekColumn> };

type RowProps = { item: SessionItem; picked: boolean; onPick: () => void; onAct: (kind: Pending["kind"]) => void; onDelete: () => void; onKeep: () => void; onOpen: (appid: string) => void };

function Actions({ item, onAct, onDelete }: Pick<RowProps, "item" | "onAct" | "onDelete">) {
  return (
    <div className="m-reveal yr-row-actions">
      <Button variant="ghost" iconOnly icon="pencil-simple" aria-label={t("Edit {} session", item.name)} title={t("Edit")} onClick={() => onAct("edit")} />
      <Button variant="ghost" iconOnly icon="scissors" aria-label={t("Split {} session", item.name)} title={t("Split")} onClick={() => onAct("split")} />
      <Button variant="ghost" iconOnly icon="arrows-left-right" aria-label={t("Move {} session to another game", item.name)} title={t("Move to another game")} onClick={() => onAct("move")} />
      <Button variant="ghost" iconOnly icon="trash" aria-label={t("Delete {} session", item.name)} title={t("Delete")} onClick={onDelete} />
    </div>
  );
}

function Row({ item, picked, onPick, onAct, onDelete, onKeep, onOpen }: RowProps) {
  return (
    <div className="m-row yr-row" data-kind={item.kind} data-picked={picked} data-live={item.live}>
      <span className="yr-row-dot" aria-hidden="true" />
      <Art appid={item.appid} name={item.name} onOpen={() => onOpen(item.appid)} />
      <div className="yr-row-text">
        <div>
          <span>{item.name}</span>
          <span className="yr-mono">{item.length_label}</span>
        </div>
        <div className="yr-row-line">
          <BrandLogo id={item.device} size={14} tile={22} color="var(--color-neutral-400)" label={item.device} className="yr-row-device" />
          <span title={item.device}>{item.time_label}</span>
          {item.detail && <span>{item.detail}</span>}
          <SessionLabels s={{ ...item, typed: item.kind === "manual" }} onKeep={onKeep} onEdit={() => onAct("edit")} />
        </div>
      </div>
      {!item.live && (
        <div className="yr-row-tools">
          <label className="m-reveal yr-pick">
            <input type="checkbox" checked={picked} onChange={onPick} aria-label={t("Pick {} {} to merge", item.name, item.time_label)} />
          </label>
          <Actions item={item} onAct={onAct} onDelete={onDelete} />
        </div>
      )}
    </div>
  );
}

function DayBar({ column }: { column: WeekColumn | undefined }) {
  if (!column) return null;
  return <span className="yr-day-bar" data-today={column.today} aria-hidden="true" style={{ width: `${Math.max(4, Math.round(column.fraction * 64))}px` }} />;
}

export function Timeline({ days, empty, change, onOpen, columns }: TimelineProps) {
  const [pending, setPending] = useState<Pending | null>(null);
  const [chosen, setPicked] = useState<number[]>([]);
  const present = new Set(days.flatMap((d) => d.items.map((i) => i.id)));
  const picked = chosen.filter((id) => present.has(id));
  const toggle = (id: number) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
  const { busy, once } = useSingleFlight();
  const root = useRef<HTMLElement>(null);
  const back = useRef<number | null>(null);
  const inBar = () => !!root.current?.querySelector(".yr-merge-bar")?.contains(document.activeElement);
  const clear = (refocus: boolean) => {
    if (refocus) back.current = picked[0] ?? null;
    setPicked([]);
  };
  useEffect(() => {
    const id = back.current;
    if (id === null) return;
    back.current = null;
    const rows = root.current?.querySelectorAll<HTMLElement>(".yr-row");
    const at = days.flatMap((d) => d.items).findIndex((i) => i.id === id);
    const row = rows?.[Math.max(0, at)];
    (row?.querySelector<HTMLElement>(".yr-pick input") ?? row?.querySelector<HTMLElement>("button"))?.focus();
  });
  const merge = () => {
    const refocus = inBar();
    return once(async () => {
      if (await change({ action: "merge", ids: picked })) clear(refocus);
    });
  };
  const remove = (item: SessionItem) => void once(() => change({ action: "delete", id: item.id }));

  return (
    <section ref={root} className="yr-timeline" aria-label={t("Sessions")}>
      {days.map((d) => (
        <div key={d.date} className="yr-day" data-today={columns?.find((c) => c.date === d.date)?.today || undefined}>
          <div className="yr-day-head">
            <span>{d.label}</span>
            <span className="yr-day-total">
              <DayBar column={columns?.find((c) => c.date === d.date)} />
              <span className="yr-mono">{d.total_label}</span>
            </span>
          </div>
          {d.items.map((item) => (
            <Row key={item.id} item={item} picked={picked.includes(item.id)} onPick={() => toggle(item.id)} onAct={(kind) => openWhenLoaded([SessionDialog], () => setPending({ kind, item }))} onDelete={() => remove(item)} onKeep={() => void once(() => change({ action: "keep_times", id: item.id }))} onOpen={onOpen} />
          ))}
        </div>
      ))}
      {empty && <p className="yr-empty">{empty}</p>}
      {picked.length > 1 && (
        <div className="yr-merge-bar" role="status">
          <Button variant="primary" icon="arrows-merge" disabled={busy} onClick={() => void merge()}>
            {tp(picked.length, "Merge {} session", "Merge {} sessions")}
          </Button>
          <Button variant="ghost" onClick={() => clear(inBar())}>
            {t("Clear")}
          </Button>
        </div>
      )}
      {pending && (
        <Deferred>
          <SessionDialog pending={pending} change={change} onClose={() => setPending(null)} />
        </Deferred>
      )}
    </section>
  );
}
