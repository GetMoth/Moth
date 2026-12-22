import { TvBrand } from "../tv/logos";
import { useEffect, useMemo, useRef, useState } from "react";
import { useApi } from "../api";
import type { LogSessionView } from "../bindings/LogSessionView";
import { Button } from "../components/Button";
import { Cover } from "../components/Cover";
import { DialogError } from "../components/DialogError";
import { Dialog } from "../components/Dialog";
import "../styles/tv-pickers.css";
import { ChipRow, type Chip } from "../pad/ChipRow";
import { longDay, minutesLabel } from "../pad/dates";
import { DayRow } from "../pad/DayRow";
import { ListChoice } from "../pad/ListChoice";
import { NumberStepper } from "../pad/NumberStepper";
import { usePadAction } from "../pad/usePadAction";
import type { ChoiceQuestion } from "../bindings/ChoiceQuestion";
import type { LogSession } from "../bindings/LogSession";
import { useShell } from "../shell/context";
import { useSingleFlight } from "../shell/useSingleFlight";
import { useUndoable } from "../shell/useUndoable";
import { OverlapPrompt } from "./OverlapPrompt";
import { useLogForm } from "./useLogForm";
import { t, tp } from "../i18n/t";

const MAX_MINUTES = 24 * 60;
const MORE = "\u0000more";
const SHOWN_GAMES = 3;

/**
 * Log missed time with a pad (frame 1n): the game as chips, the last seven days, a minus and plus for how long, and where. No
 * text field and no calendar. Focus starts on plus because how long is the one thing that always changes; Menu saves from
 * anywhere in the dialog and B cancels.
 */
export function LogDialogTv({ view, appid, onClose }: { view: LogSessionView; appid?: string; onClose: () => void }) {
  const api = useApi();
  const undoable = useUndoable();
  const { keyCtx } = useShell();
  const { form, set, pickGame, valid, entry } = useLogForm(view, appid);
  const plus = useRef<HTMLButtonElement>(null);
  const [choosing, setChoosing] = useState(false);
  const [first] = useState(form.appid);
  const step = view.step_minutes;
  const last = view.last_log;

  useEffect(() => {
    plus.current?.focus();
  }, []);

  const shown = useMemo(() => {
    const recent = view.recent.filter((id) => id !== first && view.games.some((g) => g.appid === id));
    const rest = view.games.map((g) => g.appid).filter((id) => id !== first && !recent.includes(id));
    const base = [first, ...recent, ...rest].slice(0, SHOWN_GAMES);
    return base.includes(form.appid) ? base : [...base.slice(0, SHOWN_GAMES - 1), form.appid];
  }, [first, view.games, view.recent, form.appid]);
  const name = view.games.find((g) => g.appid === form.appid)?.name ?? "";
  const minutes = Number(form.minutes);

  const { busy, once } = useSingleFlight();
  const [failed, setFailed] = useState<string | null>(null);
  const [overlap, setOverlap] = useState<{ question: ChoiceQuestion; entry: LogSession } | null>(null);
  useEffect(() => {
    if (!overlap) plus.current?.focus();
  }, [overlap]);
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
  const save = () => {
    if (!valid || overlap) return;
    void submit(entry(true));
  };
  const saveLast = () =>
    last &&
    submit({ appid: last.appid, day: view.days[0]?.date ?? view.default_day, from: new Date().toTimeString().slice(0, 5), minutes: last.minutes, store: "Manual", device: last.device, kind: "manual", ends_now: true });
  const resolveOverlap = (choice: string, remember: string | null) =>
    overlap &&
    submit({ ...overlap.entry, overlap_choice: choice, overlap_id: overlap.question.id, ...(remember ? { overlap_remember: remember } : {}) });
  const gameDevices = view.games.find((g) => g.appid === form.appid)?.devices ?? [];
  const devices = [...view.devices].sort((a, b) => Number(gameDevices.includes(b.value)) - Number(gameDevices.includes(a.value)));
  usePadAction("pad-menu", () => (keyCtx().topLayer === "log" && !overlap ? (save(), true) : false), { overLayers: true });

  const gameChips: Chip[] = [
    ...shown.map((id) => {
      const g = view.games.find((x) => x.appid === id);
      return { value: id, label: g?.name ?? id, lead: <Cover name={g?.name ?? id} appid={id} width="calc(36 * var(--tv-u))" radius="calc(6 * var(--tv-u))" /> };
    }),
    ...(view.games.length > shown.length ? [{ value: MORE, label: t("More…"), opens: true }] : []),
  ];

  return (
    <Dialog
      title={t("Log missed play")}
      onClose={onClose}
      className="dg-log dg-log-tv"
      actions={
        overlap ? (
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
        ) : (
          <>
            <Button variant="primary" disabled={!valid || busy} onClick={() => void save()}>
              {valid ? t("Save {} of {}", minutesLabel(minutes), name) : view.save_label}
            </Button>
            {last && (
              <Button variant="ghost" disabled={busy} onClick={() => void saveLast()}>
                {t("Same as last time: {}, {}", last.name, last.length_label)}
              </Button>
            )}
            <Button variant="ghost" onClick={onClose}>
              {t("Cancel")}
            </Button>
            <span className="dg-log-summary">
              {t("{} · {}", longDay(form.day), form.store)}
            </span>
          </>
        )
      }
    >
      {overlap ? (
        <div className="dg-stack">
          <OverlapPrompt key={overlap.question.id} question={overlap.question} busy={busy} onChoose={(c, r) => void resolveOverlap(c, r)} onBack={() => { setOverlap(null); setFailed(null); }} />
          <DialogError message={failed} />
        </div>
      ) : (
        <>
          <p className="dg-log-lead">{t("For play Moth couldn't see, like the Switch or a friend's PC.")}</p>
          <div className="dg-log-grid">
            <span className="dg-log-label">{t("Game")}</span>
            <ChipRow label={t("Game")} chips={gameChips} value={form.appid} onPick={(v) => (v === MORE ? setChoosing(true) : pickGame(v))} />
            <span className="dg-log-label">{t("Day")}</span>
            <DayRow days={view.days} weeks={view.earlier_weeks} value={form.day} onChange={(day) => set({ day })} />
            <span className="dg-log-label">{t("How long")}</span>
            <NumberStepper
              label={t("minutes")}
              value={Number.isFinite(minutes) ? minutes : view.default_minutes}
              min={Math.max(view.min_minutes, step)}
              max={MAX_MINUTES}
              step={step}
              format={minutesLabel}
              plusRef={plus}
              note={tp(step, "{} minute a press, hold to go faster", "{} minutes a press, hold to go faster")}
              onChange={(n) => set({ minutes: String(n) })}
            />
            <span className="dg-log-label">{t("Played on")}</span>
            <ChipRow label={t("Played on")} chips={devices.map((d) => ({ value: d.value, label: d.value }))} value={form.device} onPick={(device) => set({ device })} />
            <span className="dg-log-label">{t("Where")}</span>
            <ChipRow label={t("Where")} chips={view.stores.map((s) => ({ value: s, label: s, lead: <TvBrand id={s} kind="row" /> }))} value={form.store} onPick={(store) => set({ store })} />
            <DialogError message={failed} />
          </div>
          {choosing && (
            <ListChoice title={t("Game")} options={view.games.map((g) => ({ value: g.appid, label: g.name }))} value={form.appid} onPick={pickGame} onClose={() => setChoosing(false)} />
          )}
        </>
      )}
    </Dialog>
  );
}
