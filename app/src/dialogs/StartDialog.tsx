import { useState } from "react";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { DialogError } from "../components/DialogError";
import { useShell } from "../shell/context";
import { usePlayGame } from "../shell/usePlayGame";
import { messageOf } from "../shell/useUndoable";
import { t } from "../i18n/t";

export type StartDialogProps = { appid: string; name: string; file: string; folder: string; onClose: () => void };

/** The once-only question before Moth starts a program the person picked by hand (Phase 14). */
export function StartDialog({ appid, name, file, folder, onClose }: StartDialogProps) {
  const play = usePlayGame();
  const { bumpRevision } = useShell();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const start = async () => {
    setBusy(true);
    setFailed(null);
    try {
      await play(appid, name, true);
      bumpRevision();
      onClose();
    } catch (e) {
      setFailed(messageOf(e));
      setBusy(false);
    }
  };
  return (
    <Dialog
      title={t("Start {}?", file)}
      kicker={name}
      onClose={onClose}
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button variant="primary" icon="play" disabled={busy} onClick={() => void start()}>
            {t("Start")}
          </Button>
        </>
      }
    >
      <p className="dg-start-folder">{t("From {}", folder)}</p>
      <p>{t("You picked this program yourself, so Moth asks once before starting it. Next time Play starts it straight away.")}</p>
      <DialogError message={failed} />
    </Dialog>
  );
}
