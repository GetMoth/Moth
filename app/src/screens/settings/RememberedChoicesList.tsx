import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { RememberedChoices } from "../../bindings/RememberedChoices";
import { Button } from "../../components/Button";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";

export function RememberedChoicesList() {
  const api = useApi();
  const toast = useToast();
  const { revision, bumpRevision } = useShell();
  const [view, setView] = useState<RememberedChoices | null>(null);

  useEffect(() => {
    let live = true;
    api.getRememberedChoices().then(
      (v) => live && setView(v),
      () => live && setView(null),
    );
    return () => {
      live = false;
    };
  }, [api, revision]);

  if (!view || (view.rules.length === 0 && view.decided.length === 0)) return null;

  const run = (job: Promise<RememberedChoices>) =>
    job.then(
      (v) => {
        setView(v);
        bumpRevision();
      },
      (e) => toast(messageOf(e)),
    );

  return (
    <div className="st-choices" data-row="choices">
      {view.rules.length > 0 && (
        <>
          <h3>{t("Remembered choices")}</h3>
          <ul aria-label={t("Remembered choices")}>
            {view.rules.map((r) => (
              <li key={`${r.kind}|${r.scope}`}>
                <span>{r.text}</span>
                <Button size="sm" variant="ghost" onClick={() => void run(api.forgetChoice(r.kind, r.scope))}>
                  {r.hideOnly ? t("Hide here") : t("Ask me again")}
                </Button>
              </li>
            ))}
          </ul>
        </>
      )}
      {view.decided.length > 0 && (
        <>
          <h3>{t("Remembered choices")}</h3>
          <ul aria-label={t("Remembered choices")}>
            {view.decided.map((d) => (
              <li key={d.id}>
                <span>
                  {d.text} <small>{d.when}</small>
                </span>
                {d.undoable && (
                  <Button size="sm" variant="ghost" onClick={() => void run(api.undoDecided(d.id))}>
                    {t("Undo")}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
