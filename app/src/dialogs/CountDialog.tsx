import { useState } from "react";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Icon } from "../components/Icon";
import { t } from "../i18n/t";
import { CountRequest } from "../screens/settings/CountParts";

export type CountDialogProps = { onAnswer: (on: boolean) => void; onClose: () => void };

export function CountDialog({ onAnswer, onClose }: CountDialogProps) {
  const [seeing, setSeeing] = useState(false);
  return (
    <Dialog
      title={t("Moth's user count")}
      closeLabel={t("Close")}
      onClose={onClose}
      className="np-dialog"
      top={
        <span className="np-icon">
          <Icon name="users-three" />
        </span>
      }
      actions={
        <>
          <Button variant="ghost" onClick={() => onAnswer(false)}>
            {t("Leave me out")}
          </Button>
          <Button variant="primary" onClick={() => onAnswer(true)}>
            {t("Keep me in")}
          </Button>
        </>
      }
    >
      <div className="np-body">
        <p>
          <b>{t("Moth now counts its users.")}</b> {t("Anonymous, once a day.")}{" "}
          <button type="button" className="st-count-see" aria-expanded={seeing} onClick={() => setSeeing((o) => !o)}>
            {t("See what's sent")}
          </button>
        </p>
        {seeing && <CountRequest />}
      </div>
    </Dialog>
  );
}
