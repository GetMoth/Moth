import { useContext, useEffect, useState, type ReactNode } from "react";
import { brandOf } from "../brand/brands";
import { MarkProgress } from "../fx/MarkProgress";
import { num, t, tp, uiLang } from "../i18n/t";
import { useShell } from "../shell/context";
import { usePhone } from "../shell/usePhonePlatform";
import { SyncContext } from "../shell/sync";
import type { SyncProgress } from "../bindings/SyncProgress";
import { Button } from "./Button";
import "../styles/page-loading.css";

export type LoadingPage = "library" | "plan" | "stats";

export const STILL_LOADING_MS = 5000;
export const REPORT_AFTER_MS = 30000;

function words(page: LoadingPage) {
  if (page === "library")
    return { loading: t("Loading your library"), failed: t("Your library didn't load"), slow: t("A big library can take a minute the first time."), opens: t("Your library opens when the import is done.") };
  if (page === "plan") return { loading: t("Loading your plan"), failed: t("Your plan didn't load"), slow: t("This can take a minute the first time."), opens: t("Your plan opens when the import is done.") };
  return { loading: t("Loading your stats"), failed: t("Your stats didn't load"), slow: t("This can take a minute the first time."), opens: t("Your stats open when the import is done.") };
}

/** A count-dependent sentence with its number set apart: the number `n` is found in the translated text and wrapped. */
function Counted({ text, n }: { text: string; n: number }) {
  const raw = String(n);
  const at = text.indexOf(raw);
  if (at < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, at)}
      <span className="ld-num">{num(n)}</span>
      {text.slice(at + raw.length)}
    </>
  );
}

const names = (ids: string[]) => new Intl.ListFormat(uiLang(), { type: "conjunction" }).format(ids.map((id) => brandOf(id).label));

/** What the running import has read: games per store from the library step, so the count stays while later steps run. */
function useImportCounts(progress: SyncProgress | null, running: boolean): Map<string, number> {
  const [counts, setCounts] = useState<Map<string, number>>(() => new Map());
  const [seen, setSeen] = useState<SyncProgress | null>(null);
  if (progress !== seen) {
    setSeen(progress);
    if (progress?.phase === "library" && progress.done > 0 && progress.store !== "all") setCounts((c) => new Map(c).set(progress.store, progress.done));
  }
  const [wasRunning, setWasRunning] = useState(running);
  if (running !== wasRunning) {
    setWasRunning(running);
    if (!running) setCounts(new Map());
  }
  return counts;
}

function importLine(progress: SyncProgress, counts: Map<string, number>): { head: ReactNode; share?: number } {
  const read = [...counts.values()].reduce((a, b) => a + b, 0);
  const share = progress.phase !== "library" && progress.total > 0 ? Math.min(1, progress.done / progress.total) : undefined;
  if (progress.phase === "art" && progress.total > 0) return { head: <Counted text={t("{} / {} covers stored", progress.done, num(progress.total))} n={progress.done} />, share };
  if (read > 0) return { head: <Counted text={tp(read, "{} game from {} so far", "{} games from {} so far", names([...counts.keys()]))} n={read} />, share };
  return { head: t("Reading your games"), share };
}

function Waiting({ page, onReport }: { page: LoadingPage; onReport: () => void }) {
  const [stage, setStage] = useState(0);
  useEffect(() => {
    const slow = window.setTimeout(() => setStage(1), STILL_LOADING_MS);
    const stuck = window.setTimeout(() => setStage(2), REPORT_AFTER_MS);
    return () => {
      window.clearTimeout(slow);
      window.clearTimeout(stuck);
    };
  }, []);
  const w = words(page);
  return (
    <>
      <h2 className="ld-h">{stage ? t("Still loading") : w.loading}</h2>
      <p className="ld-p">{stage ? w.slow : " "}</p>
      {stage === 2 && (
        <span className="ld-actions">
          <Button variant="ghost" icon="paper-plane-tilt" onClick={onReport}>
            {t("Send a report")}
          </Button>
        </span>
      )}
    </>
  );
}

export type PageLoadingProps = {
  page: LoadingPage;
  title: string;
  /** Why the load failed; the page then offers Retry and a report. */
  error?: string | null;
  onRetry?: () => void;
  /** Kept under the stage: the controls the page showed while it had no data. */
  children?: ReactNode;
};

/** A page whose data is not there yet: the Moth mark with lamp light rising through it, one line, and what to do if it takes long. */
export function PageLoading({ page, title, error = null, onRetry, children }: PageLoadingProps) {
  const shell = useShell();
  const phone = usePhone();
  const sync = useContext(SyncContext);
  const progress = sync?.scope != null ? sync.progress : null;
  const counts = useImportCounts(progress, !!progress);
  const w = words(page);
  const failed = error !== null;
  const importing = !failed && progress !== null;
  const report = () => shell.openDialog({ kind: "send-report", problem: error ?? w.loading });
  const imp = importing && progress ? importLine(progress, counts) : null;
  const size = phone ? 120 : 150;
  return (
    <section className="m-page ld-page" aria-busy={!failed} aria-labelledby={`ld-${page}-h`}>
      <h1 id={`ld-${page}-h`} className="t-page-h1 ld-title">
        {title}
      </h1>
      <div className="ld-stage" role={failed ? "alert" : "status"} data-state={failed ? "failed" : importing ? "import" : "loading"}>
        <MarkProgress size={size} dim={failed} value={imp?.share} label={failed ? w.failed : w.loading} />
        {failed ? (
          <>
            <h2 className="ld-h">{w.failed}</h2>
            <p className="ld-p">{error}</p>
            <span className="ld-actions">
              {onRetry && (
                <Button variant="primary" icon="arrow-clockwise" onClick={onRetry}>
                  {t("Retry")}
                </Button>
              )}
              <Button variant="ghost" icon="paper-plane-tilt" onClick={report}>
                {t("Send a report")}
              </Button>
            </span>
          </>
        ) : imp ? (
          <>
            <h2 className="ld-h">{imp.head}</h2>
            <p className="ld-p">{w.opens}</p>
          </>
        ) : (
          <Waiting page={page} onReport={report} />
        )}
        {children}
      </div>
    </section>
  );
}
