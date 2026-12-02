import { useState } from "react";
import { useApi } from "../api";
import type { LaunchFailure } from "../bindings/LaunchFailure";
import type { StartFix } from "../bindings/StartFix";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { useToast } from "../components/toast-context";
import { useShell } from "../shell/context";
import { usePlayGame, usePlayOutcome } from "../shell/usePlayGame";
import { messageOf, useUndoToast } from "../shell/useUndoable";
import { t } from "../i18n/t";

export type WontStartDialogProps = { failure: LaunchFailure; onClose: () => void };

/** "When a game won't start" (Phase 14c): one sentence on why, the fix that fits best as the button,
 *  the rest under "Other fixes". Every word and the order come from Rust. */
export function WontStartDialog({ failure, onClose }: WontStartDialogProps) {
  const api = useApi();
  const toast = useToast();
  const play = usePlayGame();
  const outcome = usePlayOutcome();
  const showUndo = useUndoToast();
  const { openDialog, bumpRevision } = useShell();
  const [more, setMore] = useState(false);
  const [busy, setBusy] = useState(false);
  const { appid, name } = failure;

  const run = async (fix: StartFix) => {
    setBusy(true);
    try {
      switch (fix.kind) {
        case "try_again":
          onClose();
          await play(appid, name, true);
          return;
        case "start_fresh": {
          const done = await api.startFresh(appid);
          showUndo(done.toast, [done.undo]);
          onClose();
          await play(appid, name, true);
          return;
        }
        case "another_proton":
          if (fix.proton) {
            onClose();
            const result = await api.playWithProton(appid, fix.proton);
            outcome(result, appid, name, t("Starting {} with {}. Moth keeps this choice if the game runs.", name, fix.label.replace(/^Try /, "")));
            bumpRevision();
          }
          return;
        case "see_what_others_did": {
          const id = fix.url?.split("/").pop();
          if (id) await api.openProtonDb(id);
          return;
        }
        case "edit_how_it_starts":
          openDialog({ kind: "how", appid, name });
          return;
        case "use_timer":
          onClose();
          await api.playTimer(appid);
          toast(t("Recording {}.", name));
          bumpRevision();
          return;
        case "report":
          openDialog({ kind: "send-report" });
          return;
      }
    } catch (e) {
      toast(messageOf(e));
    } finally {
      setBusy(false);
    }
  };

  const [first, ...rest] = failure.fixes;
  return (
    <Dialog
      title={t("{} didn't start", name)}
      onClose={onClose}
      closeLabel={t("Close")}
      className="dg-wontstart"
      actions={
        first && (
          <Button variant="primary" disabled={busy} onClick={() => void run(first)}>
            {first.label}
          </Button>
        )
      }
    >
      <p className="dg-wontstart-reason">{failure.reason}</p>
      {first?.sub && <p className="dg-how-sub">{first.sub}</p>}
      {rest.length > 0 && (
        <div className="dg-wontstart-more">
          <Button variant="ghost" size="sm" aria-expanded={more} onClick={() => setMore((m) => !m)}>
            {t("Other fixes")}
          </Button>
          {more && (
            <ul className="dg-wontstart-list">
              {rest.map((f) => (
                <li key={f.kind + (f.proton ?? "")}>
                  <Button variant="secondary" size="sm" disabled={busy} onClick={() => void run(f)}>
                    {f.label}
                  </Button>
                  {f.sub && <span className="dg-how-sub">{f.sub}</span>}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </Dialog>
  );
}
