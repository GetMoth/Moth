import { useEffect, useId, useRef, useState } from "react";
import { TimeField } from "../components/TimeField";
import { useApi } from "../api";
import type { LogSessionView } from "../bindings/LogSessionView";
import { Button } from "../components/Button";
import { DialogError } from "../components/DialogError";
import { Dialog } from "../components/Dialog";
import { Select } from "../components/Input";
import { SegmentedControl } from "../components/SegmentedControl";
import { useToast } from "../components/toast-context";
import { messageOf, useUndoable } from "../shell/useUndoable";
import { useSingleFlight } from "../shell/useSingleFlight";
import { useDisplay } from "../shell/display";
import type { ChoiceQuestion } from "../bindings/ChoiceQuestion";
import type { LogSession } from "../bindings/LogSession";
import { GamePicker } from "./GamePicker";
import { LogDialogTv } from "./LogDialogTv";
import { OverlapPrompt } from "./OverlapPrompt";
import { LastLogRow, RecentStrip } from "./QuickLog";
import { initialForm, useLogForm } from "./useLogForm";
import { t, tp } from "../i18n/t";

const length = (m: number) => (m < 60 ? t("{}m", m) : m % 60 === 0 ? t("{}h", m / 60) : t("{}h {}m", Math.floor(m / 60), m % 60));

const options = (values: ReadonlyArray<string>) => values.map((v) => ({ value: v, label: v }));

function Form({ view, appid, timer, onClose }: { view: LogSessionView; appid?: string; timer?: boolean; onClose: () => void }) {
  const undoable = useUndoable();
  const api = useApi();
  const toast = useToast();
  const dayId = useId();
  const { form, set, pickGame, valid, entry } = useLogForm(view, appid);
  const [timing, setTiming] = useState(timer === true);
  const [endsNow, setEndsNow] = useState(false);
  const [untouched] = useState(() => JSON.stringify(initialForm(view, appid)));
  const dirty = JSON.stringify(form) !== untouched;
  const lengthId = useId();
  const deviceId = useId();
  const preset = view.presets.find((p) => String(p.minutes) === form.minutes);

  const { busy, once } = useSingleFlight();
  const [failed, setFailed] = useState<string | null>(null);
  const [overlap, setOverlap] = useState<{ question: ChoiceQuestion; entry: LogSession } | null>(null);
  const submit = (req: LogSession) =>
    once(async () => {
      setFailed(null);
      const done = await undoable(
        async () => {
          const res = await api.logSession(req);
          if (res.overlap) {
            setOverlap({ question: res.overlap, entry: req });
            return null;
          }
          return res;
        },
        undefined,
        setFailed,
      );
      if (done) onClose();
    });
  const save = () => submit(entry(endsNow));
  const last = view.last_log;
  const today = view.days[0]?.date ?? view.default_day;
  const saveLast = () =>
    last &&
    submit({ appid: last.appid, day: today, from: nowClock(), minutes: last.minutes, store: "Manual", device: last.device, kind: "manual", ends_now: true });
  const resolveOverlap = (choice: string, remember: string | null) =>
    overlap &&
    submit({ ...overlap.entry, overlap_choice: choice, overlap_id: overlap.question.id, ...(remember ? { overlap_remember: remember } : {}) });
  const stackRef = useRef<HTMLDivElement>(null);
  const wasOverlap = useRef(false);
  useEffect(() => {
    if (wasOverlap.current && !overlap) {
      stackRef.current?.querySelector<HTMLElement>("button:not(:disabled), input:not(:disabled), select:not(:disabled)")?.focus();
    }
    wasOverlap.current = overlap !== null;
  }, [overlap]);
  const minutes = Number(form.minutes);
  const saveLabel = window.innerWidth < 720 && valid && minutes > 0 && form.device ? t("Save {} on {}", length(minutes), form.device) : view.save_label;
  const hasEarlier = view.whens.some((w) => w.key === "earlier");
  const whenKey = endsNow ? "now" : hasEarlier && form.day === view.default_day ? "earlier" : form.day === view.days[1]?.date ? "yesterday" : "pick";
  const pickWhen = (key: string) => {
    setEndsNow(key === "now");
    if (key === "now") set({ day: today, from: nowClock() });
    else if (key === "earlier") set({ day: view.default_day, from: view.default_from });
    else if (key === "yesterday" && view.days[1]) set({ day: view.days[1].date });
    else document.getElementById(dayId)?.focus();
  };
  const step = (d: number) => set({ minutes: String(Math.max(view.min_minutes, (Number(form.minutes) || 0) + d * view.step_minutes)) });
  const gameDevices = view.games.find((g) => g.appid === form.appid)?.devices ?? [];
  const devices = [...view.devices].sort((a, b) => Number(gameDevices.includes(b.value)) - Number(gameDevices.includes(a.value)));
  const start = () =>
    once(async () => {
      setFailed(null);
      try {
        await api.playTimer(form.appid);
        toast(t("Timer started for {}", view.games.find((g) => g.appid === form.appid)?.name ?? t("the game")));
        onClose();
      } catch (e) {
        setFailed(messageOf(e));
      }
    });

  return (
    <Dialog
      title={view.title}
      onClose={onClose}
      className="dg-log"
      dismissOnBackdrop={!dirty && !overlap}
      actions={
        overlap ? (
          <Button variant="ghost" onClick={onClose}>{t("Cancel")}</Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose}>{t("Cancel")}</Button>
            <Button variant="ghost" onClick={() => setTiming(!timing)}>{timing ? t("Log a length instead") : t("Start a timer instead")}</Button>
            {timing ? (
              <Button variant="primary" icon="play" disabled={form.appid === "" || busy} onClick={() => void start()}>{t("Start timer")}</Button>
            ) : (
              <Button variant="primary" disabled={!valid || busy} onClick={() => void save()}>{saveLabel}</Button>
            )}
          </>
        )
      }
    >
      <div ref={stackRef} className="dg-stack">
        {overlap ? (
          <>
            <OverlapPrompt key={overlap.question.id} question={overlap.question} busy={busy} onChoose={(c, r) => void resolveOverlap(c, r)} onBack={() => { setOverlap(null); setFailed(null); }} />
            <DialogError message={failed} />
          </>
        ) : (
          <>
            {last && !timing && <LastLogRow last={last} busy={busy} onSave={() => void saveLast()} />}
            <RecentStrip view={view} appid={form.appid} onPick={pickGame} />
            <GamePicker games={view.games} value={form.appid} onPick={pickGame} />
            {timing ? (
              <p className="dg-note">{t("Timer instead of a length. Stop it in Moth.")}</p>
            ) : (
            <>
            <SegmentedControl label={t("When")} value={whenKey} onChange={pickWhen} options={view.whens.map((w) => ({ value: w.key, label: w.label }))} />
            <div className="dg-field-row">
              <Select id={dayId} label={t("Day")} value={form.day} onChange={(e) => (setEndsNow(false), set({ day: e.target.value }))} options={view.days.map((d) => ({ value: d.date, label: d.label }))} />
              <TimeField label={t("Started at")} value={form.from} onChange={(from) => (setEndsNow(false), set({ from }))} />
            </div>
            <div className="field m-field" role="group" aria-labelledby={lengthId}>
              <label id={lengthId}>{t("How long")}</label>
              <div className="dg-length">
                <SegmentedControl label={t("Length")} value={preset ? String(preset.minutes) : ""} onChange={(v) => set({ minutes: v })} options={view.presets.map((p) => ({ value: String(p.minutes), label: p.label }))} />
                <Button variant="ghost" size="sm" iconOnly icon="minus" aria-label={tp(view.step_minutes, "{} minute less", "{} minutes less")} onClick={() => step(-1)} />
                <input className="input" type="number" min={view.min_minutes} step={5} aria-label={t("Minutes")} value={form.minutes} onChange={(e) => set({ minutes: e.target.value })} />
                <Button variant="ghost" size="sm" iconOnly icon="plus" aria-label={tp(view.step_minutes, "{} minute more", "{} minutes more")} onClick={() => step(1)} />
                <span>{t("minutes")}</span>
              </div>
            </div>
            </>
            )}
            <div className="dg-field-row dg-pair">
              <Select label={t("Where")} value={form.store} onChange={(e) => set({ store: e.target.value })} options={options(view.stores)} />
              <Select label={t("Counts as")} value={form.kind} onChange={(e) => set({ kind: e.target.value })} options={view.kinds.map((k) => ({ value: k.key, label: k.label }))} />
            </div>
            <div className="field m-field" role="group" aria-labelledby={deviceId}>
              <label id={deviceId}>{t("Played on")}</label>
              <SegmentedControl className="dg-seg-wrap" label={t("Played on")} value={form.device} onChange={(v) => set({ device: v })} options={devices.map((d) => ({ value: d.value, label: d.value, icon: d.icon }))} />
            </div>
            <DialogError message={failed} />
          </>
        )}
      </div>
    </Dialog>
  );
}

const nowClock = () => new Date().toTimeString().slice(0, 5);

export function LogDialog({ appid, timer, onClose }: { appid?: string; timer?: boolean; onClose: () => void }) {
  const api = useApi();
  const toast = useToast();
  const { tv } = useDisplay();
  const [view, setView] = useState<LogSessionView | null>(null);
  const [epoch, setEpoch] = useState(0);
  const closeRef = useRef(onClose);
  useEffect(() => {
    closeRef.current = onClose;
  });
  useEffect(() => {
    let live = true;
    api.getLogSessionView().then(
      (v) => live && setView(v),
      (e: unknown) => {
        if (!live) return;
        toast(messageOf(e));
        closeRef.current();
      },
    );
    return () => {
      live = false;
    };
  }, [api, toast, epoch]);
  useEffect(() => {
    const next = new Date();
    next.setHours(24, 0, 1, 0);
    const id = window.setTimeout(() => {
      setView(null);
      setEpoch((n) => n + 1);
    }, next.getTime() - Date.now());
    return () => window.clearTimeout(id);
  }, [epoch]);
  if (!view) return null;
  return tv ? <LogDialogTv key={epoch} view={view} appid={appid} onClose={onClose} /> : <Form key={epoch} view={view} appid={appid} timer={timer} onClose={onClose} />;
}
