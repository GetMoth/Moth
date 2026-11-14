import { useEffect, useState } from "react";
import { useApi } from "../api";
import type { RemotePlayQuestion } from "../bindings/RemotePlayQuestion";
import { Button } from "../components/Button";
import { ChoiceSelect } from "../components/Input";
import { Dialog } from "../components/Dialog";
import { DialogError } from "../components/DialogError";
import { useToast } from "../components/toast-context";
import { useShell } from "../shell/context";
import { messageOf } from "../shell/useUndoable";

/** "What did you play on PS5?" after a Remote Play stream with no game picked (Phase 15a). The stream
 *  is saved only once answered; "Ask me later" keeps it in Needs you. Every word comes from Rust. */
export function RemotePlayDialog({ id, onClose }: { id: number; onClose: () => void }) {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision } = useShell();
  const [q, setQ] = useState<RemotePlayQuestion | null>(null);
  const [appid, setAppid] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);

  useEffect(() => {
    api.getRemotePlayQuestions().then((all) => {
      const found = all.find((x) => x.id === id) ?? null;
      setQ(found);
      setAppid(found?.recent[0]?.appid ?? null);
      if (!found) onClose();
    }, onClose);
  }, [api, id, onClose]);

  const run = async (call: () => Promise<string>) => {
    setBusy(true);
    setFailed(null);
    try {
      toast(await call());
      bumpRevision();
      onClose();
    } catch (e) {
      setFailed(messageOf(e));
      setBusy(false);
    }
  };

  if (!q) return null;
  const inRecent = q.recent.some((g) => g.appid === appid);
  return (
    <Dialog
      title={q.title}
      onClose={onClose}
      closeLabel={q.later_label}
      className="dg-remote"
      actions={
        <>
          <Button variant="ghost" disabled={busy} onClick={() => void run(() => api.discardRemotePlay(q.id))}>
            {q.discard_label}
          </Button>
          <Button variant="secondary" onClick={onClose}>
            {q.later_label}
          </Button>
          <Button variant="primary" disabled={!appid || busy} onClick={() => appid && void run(() => api.answerRemotePlay(q.id, appid))}>
            {q.save_label}
          </Button>
        </>
      }
    >
      <p className="dg-how-sub">
        {q.sub} {q.tag && <span className="m-unofficial">{q.tag}</span>}
      </p>
      {q.recent.length > 0 && (
        <div role="radiogroup" aria-label={q.title} className="dg-how-programs">
          {q.recent.map((g) => (
            <label key={g.appid} className="dg-how-program">
              <input type="radio" name="dg-remote-game" checked={appid === g.appid} onChange={() => setAppid(g.appid)} />
              <span className="dg-how-label">{g.name}</span>
            </label>
          ))}
        </div>
      )}
      {q.others.length > 0 && (
        <label className="dg-how-field">
          <span>{q.other_label}</span>
          <ChoiceSelect
            value={inRecent || !appid ? "" : appid}
            title={q.other_label}
            options={[{ value: "", label: "—" }, ...q.others.map((g) => ({ value: g.appid, label: g.name }))]}
            onChange={(e) => setAppid(e.target.value || null)}
          />
        </label>
      )}
      <DialogError message={failed} />
    </Dialog>
  );
}
