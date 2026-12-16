import { useEffect, useState } from "react";
import { useApi } from "../../api";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { t } from "../../i18n/t";
import { useFirstRunGate } from "../../shell/firstRunGate";
import { messageOf } from "../../shell/useUndoable";
import { CountRequest } from "../settings/CountParts";

/** The one-time note for installs updated to the count: shown before anything is counted, and marking it seen lets the count start. */
export function CountNote() {
  const api = useApi();
  const toast = useToast();
  const [shown, setShown] = useState(false);
  const [seeing, setSeeing] = useState(false);
  const { active: firstRun } = useFirstRunGate();
  useEffect(() => {
    if (firstRun) return;
    let live = true;
    void api.getUpdateView().then(
      (v) => {
        if (!live || v.count_note_seen) return;
        setShown(true);
        void api.markCountNoteSeen().catch(() => undefined);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, firstRun]);
  if (!shown) return null;
  const leaveOut = () => {
    setShown(false);
    void api.setCountMe(false).then(() => toast(t("Left out of the count.")), (e: unknown) => toast(messageOf(e)));
  };
  return (
    <section className="tn-count" aria-label={t("Moth's user count")}>
      <span className="tn-count-icon" aria-hidden="true">
        <Icon name="users-three" size={18} />
      </span>
      <div className="tn-count-body">
        <p>
          <b>{t("Moth now counts its users.")}</b> {t("Anonymous, once a day.")}{" "}
          <button type="button" className="st-count-see" aria-expanded={seeing} onClick={() => setSeeing((o) => !o)}>
            {t("See what's sent")}
          </button>
        </p>
        {seeing && <CountRequest />}
      </div>
      <div className="tn-count-acts">
        <Button size="sm" variant="secondary" onClick={() => setShown(false)}>
          {t("Keep me in")}
        </Button>
        <Button size="sm" variant="ghost" onClick={leaveOut}>
          {t("Leave me out")}
        </Button>
      </div>
    </section>
  );
}
