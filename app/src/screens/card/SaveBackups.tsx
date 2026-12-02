import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { SaveBackupCard } from "../../bindings/SaveBackupCard";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";

/** Save backups through Ludusavi (G7): when the game's saves were last backed up, or what went
 *  wrong, with "Back up now", the backup folder and restoring in Ludusavi. Nothing without Ludusavi.
 *  Every word comes from Rust. */
export function SaveBackups({ appid }: { appid: string }) {
  const api = useApi();
  const toast = useToast();
  const { revision } = useShell();
  const [card, setCard] = useState<SaveBackupCard | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    api.getSaveBackup(appid).then(
      (c) => live && setCard(c),
      () => live && setCard(null),
    );
    return () => {
      live = false;
    };
  }, [api, appid, revision]);
  if (!card) return null;
  const fail = (e: unknown) => toast(messageOf(e));
  const backUp = () => {
    setBusy(true);
    api.backUpSavesNow(appid).then(
      (done) => {
        setBusy(false);
        setCard(done.card);
        toast(done.toast);
      },
      (e: unknown) => {
        setBusy(false);
        fail(e);
      },
    );
  };
  return (
    <section className="cd-sec" aria-label={card.title} data-testid="save-backups">
      <span className="cd-label">{card.title}</span>
      <div className="cd-line">
        <span className="cd-tile" data-on={!card.failed}>
          <Icon name={card.failed ? "warning" : "floppy-disk"} />
        </span>
        <span className="cd-line-text" role="status">
          <b>{card.line}</b>
          {card.sub && <span>{card.sub}</span>}
        </span>
      </div>
      <div className="cd-pair">
        <Button variant="secondary" icon="floppy-disk" disabled={busy} onClick={backUp}>
          {busy ? card.busy_label : card.back_up_label}
        </Button>
        {card.folder_label && (
          <Button variant="secondary" icon="folder-open" onClick={() => void api.openSaveBackupFolder(appid).catch(fail)}>
            {card.folder_label}
          </Button>
        )}
        <Button variant="ghost" icon="clock-counter-clockwise" onClick={() => void api.openLudusavi().catch(fail)}>
          {card.ludusavi_label}
        </Button>
      </div>
    </section>
  );
}
