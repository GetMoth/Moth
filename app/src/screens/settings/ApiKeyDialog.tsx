import { useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { KeyStoreSetup } from "../../bindings/KeyStoreSetup";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { KeyDialogView } from "./KeyDialogView";

/** Connect itch.io or Xbox (OpenXBL), or change the saved key. Every word comes from `KeyStoreSetup.dialog`; only the masked key is ever shown. */
export function ApiKeyDialog({ store, onClose, onSaved }: { store: string; onClose: () => void; onSaved: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [setup, setSetup] = useState<KeyStoreSetup | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const latest = useRef({ toast, onClose });
  useEffect(() => {
    latest.current = { toast, onClose };
  });
  useEffect(() => {
    api.getStoreSetup(store).then(setSetup, (e: unknown) => {
      latest.current.toast(messageOf(e));
      latest.current.onClose();
    });
  }, [api, store]);

  if (!setup) return null;

  const submit = (key: string) => {
    setBusy(true);
    setError(null);
    api.setStoreKey(store, key).then(
      (done) => {
        setSetup(done);
        onSaved();
      },
      (err: unknown) => setError(messageOf(err)),
    ).finally(() => setBusy(false));
  };

  return <KeyDialogView idPrefix={`key-${store}`} copy={setup.dialog} error={error} busy={busy} onSubmit={submit} onClose={onClose} />;
}
