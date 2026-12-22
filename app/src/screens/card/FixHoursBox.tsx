import { useEffect, useRef, useState } from "react";
import { TimeField } from "../../components/TimeField";
import { useApi } from "../../api";
import type { FixHours } from "../../bindings/FixHours";
import type { HoursFix } from "../../bindings/HoursFix";
import type { LogSessionView } from "../../bindings/LogSessionView";
import { Button } from "../../components/Button";
import { Input } from "../../components/Input";
import { SegmentedControl } from "../../components/SegmentedControl";
import { useToast } from "../../components/toast-context";
import { parseHours } from "../../dialogs/fillHoursParse";
import { useLogForm } from "../../dialogs/useLogForm";
import { DayRow } from "../../pad/DayRow";
import { NumberStepper } from "../../pad/NumberStepper";
import { localToday, minutesLabel } from "../../pad/dates";
import { useDisplay } from "../../shell/display";
import { useSingleFlight } from "../../shell/useSingleFlight";
import { messageOf, useUndoable } from "../../shell/useUndoable";
import { t, tp } from "../../i18n/t";

import type { ChoiceQuestion } from "../../bindings/ChoiceQuestion";
import type { LogSession } from "../../bindings/LogSession";
import { OverlapPrompt } from "../../dialogs/OverlapPrompt";

const today = localToday;

/** Hours as typed in either decimal style; a plain 0 is allowed here (it clears the total), unlike in Fill hours. */
const parseTotal = (text: string): number | null => (/^\s*0+([.,]0*)?\s*$/.test(text) ? 0 : parseHours(text));

/** A missed session for this game: dated, so it counts in that month and year (the Log missed time form, any past day). */
function MissedSession({ appid, view, onSaved }: { appid: string; view: LogSessionView; onSaved: () => void }) {
  const api = useApi();
  const undoable = useUndoable();
  const { tv } = useDisplay();
  const { form, set, valid, entry } = useLogForm(view, appid);
  const preset = view.presets.find((p) => String(p.minutes) === form.minutes);
  const step = (d: number) => set({ minutes: String(Math.max(view.min_minutes, (Number(form.minutes) || 0) + d * view.step_minutes)) });
  const gameDevices = view.games.find((g) => g.appid === appid)?.devices ?? [];
  const devices = [...view.devices].sort((a, b) => Number(gameDevices.includes(b.value)) - Number(gameDevices.includes(a.value)));
  const { busy, once } = useSingleFlight();
  const [overlap, setOverlap] = useState<{ question: ChoiceQuestion; entry: LogSession } | null>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const wasOverlap = useRef(false);
  useEffect(() => {
    if (wasOverlap.current && !overlap) {
      boxRef.current?.querySelector<HTMLElement>("button:not(:disabled), input:not(:disabled), select:not(:disabled)")?.focus();
    }
    wasOverlap.current = overlap !== null;
  }, [overlap]);
  const submit = (req: LogSession) =>
    once(async () => {
      const done = await undoable(async () => {
        const res = await api.logSession(req);
        if (res.overlap) {
          setOverlap({ question: res.overlap, entry: req });
          return null;
        }
        return res;
      });
      if (done) {
        setOverlap(null);
        onSaved();
      }
    });
  const save = () => submit(entry(tv));
  if (overlap) {
    return (
      <div ref={boxRef} className="cd-missed" data-testid="missed-session">
        <OverlapPrompt
          key={overlap.question.id}
          question={overlap.question}
          busy={busy}
          onChoose={(c, r) => void submit({ ...overlap.entry, overlap_choice: c, overlap_id: overlap.question.id, ...(r ? { overlap_remember: r } : {}) })}
          onBack={() => setOverlap(null)}
        />
      </div>
    );
  }
  return (
    <div ref={boxRef} className="cd-missed" data-testid="missed-session">
      {tv ? (
        <>
          <DayRow days={view.days} weeks={view.earlier_weeks} value={form.day} onChange={(day) => set({ day })} />
          <NumberStepper label={t("minutes")} value={Number(form.minutes) || view.default_minutes} min={15} max={1440} step={15} format={minutesLabel} onChange={(n) => set({ minutes: String(n) })} />
        </>
      ) : (
        <>
          <div className="dg-field-row">
            <Input label={t("Day")} type="date" max={today()} value={form.day} onChange={(e) => set({ day: e.target.value })} />
            <TimeField label={t("Started at")} value={form.from} onChange={(from) => set({ from })} />
          </div>
          <div className="dg-length">
            <SegmentedControl label={t("Length")} value={preset ? String(preset.minutes) : ""} onChange={(v) => set({ minutes: v })} options={view.presets.map((p) => ({ value: String(p.minutes), label: p.label }))} />
            <Button variant="ghost" size="sm" iconOnly icon="minus" aria-label={tp(view.step_minutes, "{} minute less", "{} minutes less")} onClick={() => step(-1)} />
            <input className="input" type="number" min={view.min_minutes} step={5} aria-label={t("Minutes")} value={form.minutes} onChange={(e) => set({ minutes: e.target.value })} />
            <Button variant="ghost" size="sm" iconOnly icon="plus" aria-label={tp(view.step_minutes, "{} minute more", "{} minutes more")} onClick={() => step(1)} />
            <span>{t("minutes")}</span>
          </div>
          <div className="field m-field">
            <label aria-hidden="true">{t("Played on")}</label>
            <SegmentedControl className="dg-seg-wrap" label={t("Played on")} value={form.device} onChange={(v) => set({ device: v })} options={devices.map((d) => ({ value: d.value, label: d.value, icon: d.icon }))} />
          </div>
        </>
      )}
      <Button variant="secondary" disabled={busy || !valid || form.day > today()} onClick={() => void save()}>
        {view.save_label}
      </Button>
    </div>
  );
}

function useLogView(enabled: boolean) {
  const api = useApi();
  const toast = useToast();
  const [view, setView] = useState<LogSessionView | null>(null);
  useEffect(() => {
    if (!enabled || view) return;
    void api.getLogSessionView().then(setView, (e: unknown) => toast(messageOf(e)));
  }, [api, toast, enabled, view]);
  return view;
}

export function FixHoursBox({ fix, onFix, appid }: { fix: FixHours; onFix: (f: HoursFix) => void; appid: string }) {
  const [picked, setMode] = useState(fix.modes[0]?.id ?? "before");
  const [saved, setSaved] = useState(0);
  const logView = useLogView(picked === "session" && fix.modes.some((m) => m.id === "session"));
  const modes = fix.modes.filter((m) => m.id !== "session" || !logView || logView.games.some((g) => g.appid === appid));
  const mode = modes.some((m) => m.id === picked) ? picked : (modes[0]?.id ?? "before");
  const chosen = modes.find((m) => m.id === mode);
  return (
    <div className="cd-fix-wrap">
      {modes.length > 1 && <SegmentedControl label={t("Add time as")} value={mode} onChange={setMode} options={modes.map((m) => ({ value: m.id, label: m.label }))} />}
      {chosen && <p className="cd-fix-mode-note">{chosen.note}</p>}
      {mode === "session" ? logView && <MissedSession key={saved} appid={appid} view={logView} onSaved={() => setSaved((n) => n + 1)} /> : <TotalBox fix={fix} onFix={onFix} />}
    </div>
  );
}

function TotalBox({ fix, onFix }: { fix: FixHours; onFix: (f: HoursFix) => void }) {
  const { tv } = useDisplay();
  const [draft, setDraft] = useState<string | null>(null);
  const shown = draft ?? String(fix.value);

  const invalid = draft !== null && draft.trim() !== "" && parseTotal(draft) === null;

  const commit = () => {
    const hours = parseTotal(draft ?? "");
    if (hours === null) {
      if ((draft ?? "").trim() === "") setDraft(null);
      return;
    }
    setDraft(null);
    if (hours !== fix.value) onFix({ kind: "total", hours });
  };

  return (
    <div className="cd-fix">
      <span className="cd-fix-text">
        <b>{t("Fix total hours")}</b>
        <span>{fix.note}</span>
      </span>
      <div className="cd-stepper">
        <Button variant="secondary" iconOnly icon="minus" aria-label={t("Remove half an hour")} disabled={!fix.can_step_down} onClick={() => onFix({ kind: "step", hours: -fix.step })} />
        {tv ? (
          <output className="cd-stepper-value">{fix.value}h</output>
        ) : (
        <input
          className="input"
          type="text"
          inputMode="decimal"
          aria-label={t("Hours played")}
          aria-invalid={invalid || undefined}
          value={shown}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={() => draft !== null && commit()}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (e.key === "Enter") e.currentTarget.blur();
            else if (e.key === "Escape" && draft !== null) {
              e.stopPropagation();
              setDraft(null);
            }
          }}
        />
        )}
        <Button variant="secondary" iconOnly icon="plus" aria-label={t("Add half an hour")} onClick={() => onFix({ kind: "step", hours: fix.step })} />
      </div>
      {invalid && (
        <p className="dg-error" role="alert">
          {t("That isn't a number of hours. Try 7.5 or 7,5.")}
        </p>
      )}
      {fix.has_adjustment && (
        <Button variant="ghost" onClick={() => onFix({ kind: "use_tracked" })}>
          {t("Use recorded hours")}
        </Button>
      )}
    </div>
  );
}
