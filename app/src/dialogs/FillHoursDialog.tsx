import { memo, useCallback, useEffect, useRef, useState } from "react";
import type { FillHoursEntry } from "../bindings/FillHoursEntry";
import type { FillHoursPrompt } from "../bindings/FillHoursPrompt";
import { Button } from "../components/Button";
import { Cover } from "../components/Cover";
import { Dialog } from "../components/Dialog";
import { StepDialog } from "../pad/StepDialog";
import { pressedByPad } from "../pad/useStops";
import { useLayer } from "../shell/context";
import { useDisplay } from "../shell/display";
import { MAX_FILL_HOURS, parseHours } from "./fillHoursParse";
import { t, tp } from "../i18n/t";

export type Refusal = { message: string };

export type FillHoursDialogProps = {
  prompts: ReadonlyArray<FillHoursPrompt>;
  busy: boolean;
  error?: string | null;
  /** Why the last Save left a row alone; a new object per Save, so an edited row can tell a fresh refusal from the old one. */
  refused?: Readonly<Record<string, Refusal>>;
  onSave: (entries: FillHoursEntry[]) => void;
  onNever: (appid: string) => void;
  onLater: () => void;
};

type Status = "empty" | "valid" | "invalid" | "skipped" | "refused";
type Handle = { fill: () => void; clear: () => void };
type Tally = { valid: number; invalid: number };

const hoursLabel = (h: number) => `${Number(h.toFixed(1))}h`;
const games = (n: number) => tp(n, "{} game", "{} games");

type RowProps = {
  prompt: FillHoursPrompt;
  refusal: Refusal | undefined;
  busy: boolean;
  values: Map<string, string>;
  report: (appid: string, status: Status | null) => void;
  register: (appid: string, handle: Handle | null) => void;
  onEnter: (input: HTMLInputElement) => void;
  onNever: (appid: string) => void;
};

const Row = memo(function Row({ prompt, refusal, busy, values, report, register, onEnter, onNever }: RowProps) {
  const { appid, name, store, hltb_main: main } = prompt;
  const { tv } = useDisplay();
  const [stepping, setStepping] = useState(false);
  const [text, setText] = useState(() => values.get(appid) ?? (main !== null ? String(main) : ""));
  const [skipped, setSkipped] = useState(false);
  const [edited, setEdited] = useState<Refusal | null>(null);
  const live = refusal && refusal !== edited ? refusal : null;
  const status: Status = skipped ? "skipped" : live ? "refused" : text.trim() === "" ? "empty" : parseHours(text) === null ? "invalid" : "valid";
  const latest = useRef({ skipped, main });
  useEffect(() => {
    latest.current = { skipped, main };
  });

  useEffect(() => {
    values.set(appid, text);
  }, [values, appid, text]);
  useEffect(() => {
    report(appid, status);
  }, [report, appid, status]);
  useEffect(
    () => () => {
      report(appid, null);
      values.delete(appid);
    },
    [report, values, appid],
  );
  useEffect(() => {
    register(appid, {
      fill: () => {
        const { skipped: off, main: time } = latest.current;
        if (!off && time !== null) setText((cur) => (cur.trim() === "" ? String(time) : cur));
      },
      clear: () => setText(""),
    });
    return () => register(appid, null);
  }, [register, appid]);

  const message = live ? live.message : status === "invalid" ? t("Enter hours above 0 and up to {}, like 12 or 7,5.", MAX_FILL_HOURS) : null;
  const errorId = `fh-err-${appid}`;
  return (
    <div role="row" className="fh-row" data-status={status}>
      <div role="cell" className="fh-cover">
        <Cover name={name} appid={appid} width={36} />
      </div>
      <div role="cell" className="fh-name">
        <span className="fh-title">{name}</span>
        <span className="fh-store">{store}</span>
      </div>
      <div role="cell" className="fh-hltb">
        {main !== null ? (
          <span>{hoursLabel(main)}</span>
        ) : (
          <span title={t("No HowLongToBeat time yet")} aria-label={t("No HowLongToBeat time yet")}>
            —
          </span>
        )}
      </div>
      <div role="cell" className="fh-hours">
        <input
          className="input"
          type="text"
          inputMode="decimal"
          data-fill-input=""
          aria-label={t("Hours for {}", name)}
          aria-invalid={status === "invalid" || status === "refused"}
          aria-describedby={message ? errorId : undefined}
          placeholder="12"
          value={text}
          disabled={skipped}
          readOnly={busy}
          {...(tv ? { inputMode: "none" as const, onClick: () => pressedByPad() && !skipped && !busy && setStepping(true) } : {})}
          onChange={(e) => {
            setText(e.target.value);
            if (live) setEdited(live);
          }}
          onKeyDown={(e) => {
            if (e.key !== "Enter" || e.nativeEvent.isComposing || e.keyCode === 229) return;
            e.preventDefault();
            onEnter(e.currentTarget);
          }}
        />
      </div>
      <div role="cell" className="fh-actions">
        <Button variant="ghost" size="sm" aria-label={skipped ? t("Include {}", name) : t("Skip {}", name)} aria-pressed={skipped} disabled={busy} onClick={() => setSkipped((s) => !s)}>
          {skipped ? t("Include") : t("Skip")}
        </Button>
        <Button variant="ghost" size="sm" aria-label={t("Never ask about {}", name)} disabled={busy} onClick={() => onNever(appid)}>
          {t("Never ask")}
        </Button>
      </div>
      {stepping && <StepDialog title={t("Hours for {}", name)} label={t("hours")} value={parseHours(text) ?? main ?? 10} min={0.5} max={MAX_FILL_HOURS} step={0.5} format={hoursLabel} onChange={(h) => setText(String(h))} onClose={() => setStepping(false)} />}
      {message && (
        <div className="fh-error dg-error" id={errorId} role="alert">
          {message}
        </div>
      )}
    </div>
  );
});

export function FillHoursDialog({ prompts, busy, error = null, refused, onSave, onNever, onLater }: FillHoursDialogProps) {
  useLayer("finish", true, onLater);
  const [values] = useState(() => new Map<string, string>());
  const [statuses] = useState(() => new Map<string, Status>());
  const [handles] = useState(() => new Map<string, Handle>());
  const counts = useRef<Tally>({ valid: 0, invalid: 0 });
  const grid = useRef<HTMLDivElement>(null);
  const [tally, setTally] = useState<Tally>({ valid: 0, invalid: 0 });

  const report = useCallback(
    (appid: string, status: Status | null) => {
      const old = statuses.get(appid);
      if (status === null) statuses.delete(appid);
      else statuses.set(appid, status);
      const c = counts.current;
      const next = { valid: c.valid - (old === "valid" ? 1 : 0) + (status === "valid" ? 1 : 0), invalid: c.invalid - (old === "invalid" ? 1 : 0) + (status === "invalid" ? 1 : 0) };
      if (next.valid === c.valid && next.invalid === c.invalid) return;
      counts.current = next;
      setTally(next);
    },
    [statuses],
  );
  const register = useCallback((appid: string, handle: Handle | null) => void (handle ? handles.set(appid, handle) : handles.delete(appid)), [handles]);

  const save = useCallback(() => {
    if (busy || counts.current.invalid > 0 || counts.current.valid === 0) return;
    const entries: FillHoursEntry[] = [];
    for (const p of prompts) {
      const hours = statuses.get(p.appid) === "valid" ? parseHours(values.get(p.appid) ?? "") : null;
      if (hours !== null) entries.push({ appid: p.appid, hours });
    }
    if (entries.length > 0) onSave(entries);
  }, [busy, prompts, statuses, values, onSave]);

  const enter = useCallback(
    (input: HTMLInputElement) => {
      const all = Array.from(grid.current?.querySelectorAll<HTMLInputElement>("input[data-fill-input]:not(:disabled)") ?? []);
      const next = all[all.indexOf(input) + 1];
      if (next) next.focus();
      else save();
    },
    [save],
  );

  const one = prompts.length === 1;
  const withTime = prompts.some((p) => p.hltb_main !== null);
  const { valid, invalid } = tally;
  const status = invalid > 0 ? tp(invalid, "{2} to save. {1} row needs fixing first.", "{2} to save. {1} rows need fixing first.", games(valid)) : t("{} of {} to save.", valid, games(prompts.length));

  return (
    <Dialog
      title={t("Finished, with no hours")}
      onClose={onLater}
      dismissOnBackdrop={false}
      className="fh-dialog"
      actions={
        <>
          <span className="fh-count" aria-live="polite">
            {status}
          </span>
          <Button variant="ghost" onClick={onLater} disabled={busy}>
            {t("Not now")}
          </Button>
          <Button variant="primary" onClick={save} disabled={busy || valid === 0 || invalid > 0}>
            {valid > 0 ? t("Save {}", games(valid)) : t("Save")}
          </Button>
        </>
      }
    >
      <div className="dg-stack">
        <span>{one ? prompts[0]!.body : t("{} are marked finished but have no hours.", games(prompts.length))}</span>
        <span>{t("Hours you enter count as from before Moth. Empty rows stay as they are.")}</span>
        {!one && (
          <div className="fh-tools">
            <Button variant="secondary" size="sm" disabled={busy || !withTime} onClick={() => handles.forEach((h) => h.fill())}>
              {t("Fill all from HowLongToBeat")}
            </Button>
            <Button variant="ghost" size="sm" disabled={busy} onClick={() => handles.forEach((h) => h.clear())}>
              {t("Clear all")}
            </Button>
          </div>
        )}
        <div ref={grid} role="table" aria-label={t("Finished games with no hours")} className="fh-grid">
          <div role="row" className="fh-row fh-head">
            <div role="columnheader" className="fh-cover">
              <span className="m-sr-only">{t("Cover")}</span>
            </div>
            <div role="columnheader">{t("Game")}</div>
            <div role="columnheader" className="fh-hltb">
              {t("HowLongToBeat")}
            </div>
            <div role="columnheader" className="fh-hours">
              {t("Hours played")}
            </div>
            <div role="columnheader" className="fh-actions">
              <span className="m-sr-only">{t("Actions")}</span>
            </div>
          </div>
          {prompts.map((p) => (
            <Row key={p.appid} prompt={p} refusal={refused?.[p.appid]} busy={busy} values={values} report={report} register={register} onEnter={enter} onNever={onNever} />
          ))}
        </div>
        {error && (
          <span className="dg-error" role="alert">
            {error}
          </span>
        )}
      </div>
    </Dialog>
  );
}
