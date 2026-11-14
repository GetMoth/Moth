import { useEffect, useRef } from "react";
import { useApi } from "../api";
import type { MothApi } from "../api/MothApi";
import { useShell } from "./context";

const recording = new WeakSet<Promise<unknown>>();

/** Never throws and never rejects: a failure of recording itself must not raise another problem. */
export function reportProblem(api: Pick<MothApi, "recordProblem">, message: string, detail?: string): void {
  try {
    const p = Promise.resolve(api.recordProblem(message, detail));
    recording.add(p);
    p.catch(() => undefined);
  } catch {
    return;
  }
}

/** Phase 12e: frontend problems go to Rust's local problems log; nothing leaves the device from here. */
export function useProblemCapture() {
  const api = useApi();
  useEffect(() => {
    const onError = (e: ErrorEvent) => reportProblem(api, e.message || "Window error", e.error instanceof Error ? (e.error.stack ?? undefined) : `${e.filename}:${e.lineno}`);
    const onRejection = (e: PromiseRejectionEvent) => {
      if (recording.has(e.promise)) return;
      const r: unknown = e.reason;
      reportProblem(api, `Unhandled rejection: ${r instanceof Error ? r.message : String(r)}`, r instanceof Error ? r.stack : undefined);
    };
    window.addEventListener("error", onError);
    window.addEventListener("unhandledrejection", onRejection);
    return () => {
      window.removeEventListener("error", onError);
      window.removeEventListener("unhandledrejection", onRejection);
    };
  }, [api]);
}

/** After a crash Rust offers a report once per launch; the dialog says what happened. */
export function useCrashOffer() {
  const api = useApi();
  const { openDialog } = useShell();
  const asked = useRef(false);
  useEffect(() => {
    if (asked.current) return;
    asked.current = true;
    api.getCrashOffer().then(
      (offer) => offer && openDialog({ kind: "send-report", problem: "crash" }),
      () => undefined,
    );
  }, [api, openDialog]);
}

