import { useContext, useEffect, useState, type ReactNode } from "react";
import { MarkProgress } from "../fx/MarkProgress";
import { t } from "../i18n/t";
import { useShell } from "../shell/context";
import { usePhone } from "../shell/usePhonePlatform";
import { SyncContext } from "../shell/sync";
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

/** The import line from Rust (`SyncProgress.line`): text at even places, numbers at odd ones; the count is lit, a total after it is not. */
function ImportHead({ line }: { line: string[] }) {
  return <>{line.map((part, i) => (i % 2 === 0 ? part : <span key={i} className={i === 1 ? "ld-num" : "ld-of"}>{part}</span>))}</>;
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
      <h2 className="ld-h" aria-live="polite">
        {stage ? t("Still loading") : w.loading}
      </h2>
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
  const w = words(page);
  const failed = error !== null;
  const imp = !failed && progress && progress.line.length > 0 ? progress : null;
  const share = imp && imp.phase !== "library" && imp.total > 0 ? Math.min(1, imp.done / imp.total) : undefined;
  const report = () => shell.openDialog({ kind: "send-report", problem: error ?? w.loading });
  const size = phone ? 120 : 150;
  return (
    <section className="m-page ld-page" aria-labelledby={`ld-${page}-h`}>
      <h1 id={`ld-${page}-h`} className="t-page-h1 ld-title">
        {title}
      </h1>
      <div className="ld-stage" role={failed ? "alert" : undefined} data-state={failed ? "failed" : imp ? "import" : "loading"}>
        <MarkProgress size={size} dim={failed} value={share} label={failed ? w.failed : w.loading} progress={imp ? imp.line.join("") : undefined} />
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
            <h2 className="ld-h">
              <ImportHead line={imp.line} />
            </h2>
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
