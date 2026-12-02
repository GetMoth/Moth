import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { useLayer } from "../shell/context";
import { t } from "../i18n/t";

export type FinishedWhenDialogProps = {
  /** The game's name, or how many games are being finished. */
  subject: string;
  onChoose: (beforeMoth: boolean) => void;
  onClose: () => void;
};

export function FinishedWhenDialog({ subject, onChoose, onClose }: FinishedWhenDialogProps) {
  useLayer("finish", true, onClose);
  return (
    <Dialog
      title={t("When did you finish?")}
      kicker={t("Mark finished")}
      onClose={onClose}
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button variant="secondary" onClick={() => onChoose(true)}>
            {t("Finished before Moth")}
          </Button>
          <Button variant="primary" onClick={() => onChoose(false)}>
            {t("Finished now")}
          </Button>
        </>
      }
    >
      <div className="dg-stack">
        <span>{subject}</span>
        <span>{t("Games finished before Moth stay finished but are left out of Stats.")}</span>
      </div>
    </Dialog>
  );
}
