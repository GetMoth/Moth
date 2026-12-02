import { useEffect, useId, useRef, useState } from "react";
import { useApi } from "../api";
import type { CrashOffer } from "../bindings/CrashOffer";
import type { ReportPreview } from "../bindings/ReportPreview";
import type { ResultAction } from "../bindings/ResultAction";
import type { SendOutcome } from "../bindings/SendOutcome";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Icon } from "../components/Icon";
import { PlainTextarea } from "../components/Input";
import { LAYER_RANK } from "../pad/promptRegistry";
import { promptsFor } from "../pad/prompts";
import { usePadAction } from "../pad/usePadAction";
import { usePrompts } from "../pad/usePrompts";
import { DialogError } from "../components/DialogError";
import { useToast } from "../components/toast-context";
import { messageOf } from "../shell/useUndoable";
import { t } from "../i18n/t";
import { ReportSections } from "./ReportSections";

const NOTE_DEBOUNCE_MS = 400;

type Phase = { kind: "compose" } | { kind: "sending" } | { kind: "result"; outcome: SendOutcome };

/** The one Send a report dialog: crash, catalogued and manual reports alike. Every word is Rust's; the sections are the real report. */
export function SendReportDialog({ problem, onClose }: { problem?: string; onClose: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [view, setView] = useState<ReportPreview | null>(null);
  const [offer, setOffer] = useState<CrashOffer | null>(null);
  const [never, setNever] = useState(false);
  const [note, setNote] = useState("");
  const [phase, setPhase] = useState<Phase>({ kind: "compose" });
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const noteId = useId();
  const crash = problem === "crash";

  const [previewNote, setPreviewNote] = useState(note);
  useEffect(() => {
    const timer = setTimeout(() => setPreviewNote(note), NOTE_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [note]);

  const loaded = useRef(false);
  const latest = useRef({ toast, onClose });
  useEffect(() => {
    latest.current = { toast, onClose };
  });
  useEffect(() => {
    let live = true;
    api.buildReportPreview(previewNote, problem).then(
      (v) => {
        if (!live) return;
        loaded.current = true;
        setView(v);
      },
      (e: unknown) => {
        if (!live) return;
        latest.current.toast(messageOf(e));
        if (!loaded.current) latest.current.onClose();
      },
    );
    return () => {
      live = false;
    };
  }, [api, previewNote, problem]);

  useEffect(() => {
    if (!crash) return;
    let live = true;
    api.getCrashOffer().then((o) => live && setOffer(o), () => undefined);
    return () => {
      live = false;
    };
  }, [api, crash]);

  const close = () => {
    if (crash) void api.answerCrashOffer(never).catch(() => undefined);
    onClose();
  };
  const run = async (work: () => Promise<string | null | void>) => {
    setBusy(true);
    setFailed(null);
    try {
      const said = await work();
      if (said) toast(said);
    } catch (e) {
      setFailed(messageOf(e));
    } finally {
      setBusy(false);
    }
  };
  const send = async () => {
    setPhase({ kind: "sending" });
    setFailed(null);
    try {
      setPhase({ kind: "result", outcome: await api.sendReport(note, problem) });
    } catch (e) {
      setFailed(messageOf(e));
      setPhase({ kind: "compose" });
    }
  };
  const act = (a: ResultAction) => {
    if (a.button === "close") close();
    else if (a.button === "save_to_file") void run(() => api.saveReportToFile(note, problem));
    else void send();
  };

  const composing = phase.kind === "compose";
  usePrompts("send-report", promptsFor(composing ? "report" : "dialog"), LAYER_RANK + 1);
  usePadAction("pad-y", () => (view && composing && !busy ? (void run(() => api.saveReportToFile(note, problem)), true) : false), { overLayers: true, enabled: composing });

  if (!view) return null;
  if (phase.kind !== "compose") {
    const outcome = phase.kind === "result" ? phase.outcome : null;
    return (
      <Dialog title={view.title} onClose={outcome ? close : () => undefined} className="rp-dialog" dismissOnBackdrop={!!outcome}>
        <div className="rp-body rp-result" data-result={outcome?.result ?? "sending"} role="status" aria-live="polite">
          <div className="rp-result-line">
            <Icon name={outcome ? (outcome.result === "sent" ? "check-circle" : "warning-circle") : "circle-notch"} size={22} />
            <span className="rp-result-text">{outcome ? outcome.message : t("Sending")}</span>
          </div>
          {outcome?.report_id && <p className="rp-note">{t("Report id {}", outcome.report_id)}</p>}
          {outcome?.issue_number != null && <p className="rp-note">{t("Issue #{}", outcome.issue_number)}</p>}
        </div>
        <DialogError message={failed} />
        {outcome && (
          <div className="dialog-actions">
            {outcome.actions.map((a) => (
              <Button key={a.button} variant={a.lamp ? "primary" : "secondary"} disabled={busy} onClick={() => act(a)}>
                {a.label}
              </Button>
            ))}
          </div>
        )}
      </Dialog>
    );
  }
  return (
    <Dialog
      title={view.title}
      onClose={close}
      className="rp-dialog"
      closeLabel={view.close_cta}
      actions={
        <>
          <Button variant="ghost" icon="github-logo" disabled={busy} onClick={() => void run(async () => (await api.openReportIssue(problem), null))}>
            {view.github_short}
          </Button>
          <Button variant="secondary" icon="floppy-disk" disabled={busy} onClick={() => void run(() => api.saveReportToFile(note, problem))}>
            {view.save_cta}
          </Button>
          <Button variant="primary" icon="paper-plane-tilt" disabled={busy} onClick={() => void send()}>
            {view.send_cta}
          </Button>
        </>
      }
    >
      <div className="rp-body" data-stick-focus="1">
        <p className="rp-about" data-testid="report-about">
          {view.about}
        </p>
        <p className="rp-intro">{view.intro}</p>
        <div className="field m-field">
          <label htmlFor={noteId}>{view.note_label}</label>
          <PlainTextarea id={noteId} className="input rp-what" rows={3} keyboardTitle={view.note_label} placeholder={view.note_placeholder} value={note} onChange={(e) => setNote(e.target.value)} />
        </div>
        <ReportSections sections={view.sections} />
        <p className="rp-note">{view.github_note}</p>
        <DialogError message={failed} />
        {crash && offer && (
          <label className="rp-check">
            <input type="checkbox" checked={never} onChange={(e) => setNever(e.target.checked)} />
            {offer.never_label}
          </label>
        )}
      </div>
    </Dialog>
  );
}
