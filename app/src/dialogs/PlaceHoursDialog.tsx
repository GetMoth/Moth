import { useEffect, useMemo, useRef, useState } from "react";
import { TimeField } from "../components/TimeField";
import { useApi } from "../api";
import type { PlacementCheck } from "../bindings/PlacementCheck";
import type { PlacementDayInput } from "../bindings/PlacementDayInput";
import type { PlacementGroup } from "../bindings/PlacementGroup";
import type { PlacementQuestion } from "../bindings/PlacementQuestion";
import type { PlacementView } from "../bindings/PlacementView";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Select } from "../components/Input";
import { DialogError } from "../components/DialogError";
import { useToast } from "../components/toast-context";
import { NumberStepper } from "../pad/NumberStepper";
import { clockLabel, minutesLabel } from "../pad/dates";
import { LAYER_RANK } from "../pad/promptRegistry";
import { promptsFor } from "../pad/prompts";
import { usePadAction } from "../pad/usePadAction";
import { usePrompts } from "../pad/usePrompts";
import { useShell } from "../shell/context";
import { useDisplay } from "../shell/display";
import { useSingleFlight } from "../shell/useSingleFlight";
import { t } from "../i18n/t";
import { messageOf, useUndoable } from "../shell/useUndoable";

const STEP = 15;
const DAY_MINUTES = 1440;

type Row = { date: string; label: string; minutes: number; start: string };

const rowsOf = (q: PlacementQuestion): Row[] => q.days.map((d) => ({ date: d.date, label: d.label, minutes: d.minutes, start: d.start_time }));
const byDate = (a: { date: string }, b: { date: string }) => (a.date < b.date ? -1 : a.date > b.date ? 1 : 0);

function useCheck(id: string, days: PlacementDayInput[]): PlacementCheck | null {
  const api = useApi();
  const [check, setCheck] = useState<PlacementCheck | null>(null);
  useEffect(() => {
    let live = true;
    api.checkPlacement(id, days).then(
      (c) => live && setCheck(c),
      (e: unknown) => live && setCheck({ ok: false, message: messageOf(e), total_label: "" }),
    );
    return () => {
      live = false;
    };
  }, [api, id, days]);
  return check;
}

function DayRowView({ row, onChange, onRemove }: { row: Row; onChange: (patch: Partial<Row>) => void; onRemove: () => void }) {
  const { tv } = useDisplay();
  const set = (minutes: number) => onChange({ minutes: Math.min(DAY_MINUTES, Math.max(0, Number.isFinite(minutes) ? Math.round(minutes) : 0)) });
  if (tv) {
    const [h = 0, m = 0] = row.start.split(":").map(Number);
    return (
      <div className="dg-day dg-day-tv">
        <span className="dg-day-label">{row.label}</span>
        <NumberStepper label={t("time on {}", row.label)} value={row.minutes} min={0} max={DAY_MINUTES} step={STEP} format={minutesLabel} onChange={set} />
        <NumberStepper label={t("start on {}", row.label)} value={h * 60 + m} min={0} max={DAY_MINUTES - 30} step={30} format={clockLabel} onChange={(n) => onChange({ start: clockLabel(n) })} />
        <Button variant="ghost" size="sm" iconOnly icon="x" aria-label={t("Remove {}", row.label)} onClick={onRemove} />
      </div>
    );
  }
  return (
    <div className="dg-day">
      <span className="dg-day-label">{row.label}</span>
      <div className="dg-step">
        <Button variant="ghost" size="sm" iconOnly icon="minus" aria-label={t("Less time on {}", row.label)} onClick={() => set(row.minutes - STEP)} />
        <input className="input" type="number" min={0} max={DAY_MINUTES} step={STEP} aria-label={t("Minutes on {}", row.label)} value={row.minutes} onChange={(e) => set(Number(e.target.value))} />
        <Button variant="ghost" size="sm" iconOnly icon="plus" aria-label={t("More time on {}", row.label)} onClick={() => set(row.minutes + STEP)} />
      </div>
      <TimeField aria-label={t("Start time on {}", row.label)} value={row.start} onChange={(start) => onChange({ start })} />
      <Button variant="ghost" size="sm" iconOnly icon="x" aria-label={t("Remove {}", row.label)} onClick={onRemove} />
    </div>
  );
}

function Form({ group, question: q, onClose }: { group: PlacementGroup; question: PlacementQuestion; onClose: () => void }) {
  const api = useApi();
  const undoable = useUndoable();
  const { bumpRevision } = useShell();
  const [rows, setRows] = useState<Row[]>(() => rowsOf(q));
  const input = useMemo<PlacementDayInput[]>(() => rows.map((r) => ({ date: r.date, start_time: r.start, minutes: r.minutes })), [rows]);
  const check = useCheck(q.id, input);
  const free = useMemo(() => {
    const taken = new Set(rows.map((r) => r.date));
    const all = [...q.days.map((d) => ({ date: d.date, label: d.label, start: d.start_time })), ...q.other_days.map((d) => ({ date: d.date, label: d.label, start: d.start_time }))];
    return all.filter((d) => !taken.has(d.date)).sort(byDate);
  }, [rows, q]);

  usePrompts("save-dialog", promptsFor("log"), LAYER_RANK);
  const patch = (date: string, p: Partial<Row>) => setRows((rs) => rs.map((r) => (r.date === date ? { ...r, ...p } : r)));
  const addDay = (date: string) => {
    const day = free.find((d) => d.date === date);
    if (day) setRows((rs) => [...rs, { date, label: day.label, minutes: 0, start: day.start }].sort(byDate));
  };
  const toast = useToast();
  const toastRef = useRef(toast);
  useEffect(() => {
    toastRef.current = toast;
  });
  const unseen = useRef<string | null>(null);
  useEffect(
    () => () => {
      if (unseen.current) toastRef.current(unseen.current);
    },
    [],
  );
  const close = () => {
    unseen.current = null;
    onClose();
  };
  const { busy, once } = useSingleFlight();
  const [failed, setFailed] = useState<string | null>(null);
  const finish = (run: () => Promise<{ summary: string; undo: string }>) =>
    once(async () => {
      setFailed(null);
      unseen.current = null;
      const done = await undoable(run, (d) => d.summary, (message) => {
        setFailed(message);
        unseen.current = message;
        bumpRevision();
      });
      if (done && group.questions.length === 1) close();
      return !!done;
    });
  usePadAction(
    "pad-menu",
    () => {
      if (check?.ok && !busy) void finish(() => api.placeStoreHours(q.id, input));
      return true;
    },
    { overLayers: true },
  );

  return (
    <Dialog
      dismissOnBackdrop={JSON.stringify(rows) === JSON.stringify(rowsOf(q))}
      title={t("Place the missing hours")}
      onClose={close}
      className="dg-place"
      actions={
        <>
          <Button variant="ghost" onClick={close}>{t("Cancel")}</Button>
          <Button variant="secondary" disabled={busy} onClick={() => void finish(() => api.markNotPlay(q.id))}>{t("Not played")}</Button>
          <Button variant="primary" disabled={!check?.ok || busy} onClick={() => void finish(() => api.placeStoreHours(q.id, input))}>{t("Place the hours")}</Button>
        </>
      }
    >
      <div className="dg-stack">
        <div className="dg-place-title">{q.title}</div>
        <div className="dg-place-note">{q.basis_note} {t("Enter when you played each day, or choose Not played.")}</div>
        <div className="dg-days">
          {rows.map((r) => (
            <DayRowView key={r.date} row={r} onChange={(p) => patch(r.date, p)} onRemove={() => setRows((rs) => rs.filter((x) => x.date !== r.date))} />
          ))}
        </div>
        <div className="dg-place-tools">
          <Select aria-label={t("Add a day")} value="" onChange={(e) => addDay(e.target.value)} options={[{ value: "", label: t("Add a day…") }, ...free.map((d) => ({ value: d.date, label: d.label }))]} />
          <Button variant="ghost" size="sm" icon="arrows-out-line-horizontal" onClick={() => setRows(rowsOf(q))}>{t("Reset to suggested")}</Button>
          {group.questions.length > 1 && (
            <Button variant="ghost" size="sm" icon="magic-wand" disabled={busy} onClick={() => void finish(() => api.placeAllSuggested(group.key)).then((ok) => ok && close())}>{t("Use suggested days for all games")}</Button>
          )}
        </div>
        <div className="dg-total" data-ok={check?.ok ?? false}>
          <span>{t("Placed")}</span>
          <span>{check?.total_label}</span>
        </div>
        <div className="dg-error" role="status">{check?.message}</div>
        <DialogError message={failed} />
      </div>
    </Dialog>
  );
}

function useGroup(key: string, onClose: () => void): PlacementGroup | undefined {
  const api = useApi();
  const toast = useToast();
  const { revision } = useShell();
  const [view, setView] = useState<PlacementView | null>(null);
  const closeRef = useRef(onClose);
  useEffect(() => {
    closeRef.current = onClose;
  });
  const loaded = useRef(false);
  useEffect(() => {
    let live = true;
    api.getPendingPlacements().then(
      (v) => {
        if (!live) return;
        loaded.current = true;
        setView(v);
      },
      (e: unknown) => {
        if (!live) return;
        toast(messageOf(e));
        if (!loaded.current) closeRef.current();
      },
    );
    return () => {
      live = false;
    };
  }, [api, toast, revision]);
  const group = view?.groups.find((g) => g.key === key);
  useEffect(() => {
    if (view && !group) onClose();
  }, [view, group, onClose]);
  return group;
}

export function PlaceHoursDialog({ group: key, onClose }: { group: string; onClose: () => void }) {
  const group = useGroup(key, onClose);
  const question = group?.questions[0];
  return group && question ? <Form key={question.id} group={group} question={question} onClose={onClose} /> : null;
}
