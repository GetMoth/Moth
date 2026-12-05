import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import type { CheckView } from "../../bindings/CheckView";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { LoadFailed } from "../../components/LoadFailed";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";

const mark = () => ({ pass: t("OK"), warn: t("Warning"), fail: t("Failed") }) as const;

/** Settings → Help → Test this device: a read-only look at the data, sign-ins, sync and this device. */
export function CheckDevice() {
  const api = useApi();
  const toast = useToast();
  const [view, setView] = useState<CheckView | null>(null);
  const [running, setRunning] = useState(false);

  const [error, setError] = useState<string | null>(null);
  const load = useCallback(() => {
    let live = true;
    api.getSelfCheckView().then(
      (v) => {
        if (!live) return;
        setView(v);
        setError(null);
      },
      (e: unknown) => live && setError(messageOf(e)),
    );
    return () => {
      live = false;
    };
  }, [api]);
  useEffect(() => load(), [load]);

  if (!view) return error ? <LoadFailed message={error} onRetry={() => {
          setError(null);
          load();
        }} /> : null;
  const run = (online: boolean) => {
    setRunning(true);
    api
      .runSelfCheck(online)
      .then(setView, (e: unknown) => toast(messageOf(e)))
      .finally(() => setRunning(false));
  };
  return (
    <details className="st-fold" data-row="check-device">
      <summary>
        <Icon name="stethoscope" size={18} />
        <span className="st-row-text">
          <span className="st-row-label">{view.title}</span>
          <span className="st-row-sub">{view.intro}</span>
        </span>
      </summary>
      <div className="st-name">
        <Button size="sm" variant="secondary" icon="stethoscope" disabled={running} onClick={() => run(false)}>
          {running ? view.running : view.run_cta}
        </Button>
        <Button size="sm" variant="ghost" disabled={running} onClick={() => run(true)}>
          {view.online_cta}
        </Button>
      </div>
      {view.last ? (
        <>
          <p className="st-note" data-row="check-summary">
            {view.summary}
          </p>
          {view.last.groups.map((g) => (
            <div key={g.id} data-check-group={g.id}>
              <h4 className="st-row-label">{g.title}</h4>
              {g.lines.map((l) => (
                <div key={l.id} className="st-row" data-check-line={l.id} data-status={l.status}>
                  <span className="st-row-text">
                    <span className="st-row-label">{l.label}</span>
                    <span className="st-row-sub">{l.reason}</span>
                  </span>
                  <span className="st-note">{mark()[l.status]}</span>
                </div>
              ))}
            </div>
          ))}
        </>
      ) : (
        <p className="st-note">{view.none_yet}</p>
      )}
    </details>
  );
}
