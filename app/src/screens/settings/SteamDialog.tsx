import { useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { SteamSetup } from "../../bindings/SteamSetup";
import { Input } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { KeyDialogView } from "./KeyDialogView";

/**
 * Connect Steam, or change the saved key. Every word comes from `SteamSetup.dialog` (and `note`, the Steam row's warning);
 * only the masked key is ever shown.
 */
export function SteamDialog({ note, onClose, onSaved }: { note?: string | null; onClose: () => void; onSaved: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [steamId, setSteamId] = useState("");
  const [setup, setSetup] = useState<SteamSetup | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const latest = useRef({ toast, onClose });
  useEffect(() => {
    latest.current = { toast, onClose };
  });
  useEffect(() => {
    api.getSteamSetup().then(
      (s) => {
        setSetup(s);
        setSteamId(s.steam_id ?? "");
      },
      (e: unknown) => {
        latest.current.toast(messageOf(e));
        latest.current.onClose();
      },
    );
  }, [api]);

  if (!setup) return null;

  const submit = (key: string) => {
    setBusy(true);
    setError(null);
    api.setSteamCredentials(key, steamId.trim()).then(
      (done) => {
        setSetup(done);
        setSteamId(done.steam_id ?? "");
        onSaved();
      },
      (err: unknown) => setError(messageOf(err)),
    ).finally(() => setBusy(false));
  };

  return (
    <KeyDialogView idPrefix="steam" copy={setup.dialog} error={error} busy={busy} onSubmit={submit} onClose={onClose}>
      <Input label={setup.dialog.id_label} value={steamId} inputMode="numeric" autoComplete="off" onChange={(e) => setSteamId(e.target.value)} />
      {note && <p className="st-note">{note}</p>}
    </KeyDialogView>
  );
}
