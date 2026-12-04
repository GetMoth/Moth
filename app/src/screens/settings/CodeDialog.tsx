import { useEffect, useRef, useState, type FormEvent } from "react";
import { useApi } from "../../api";
import type { CodeDialogCopy } from "../../bindings/CodeDialogCopy";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { t } from "../../i18n/t";
import { messageOf } from "../../shell/useUndoable";

export type CodeDialogProps = { store: string; copy: CodeDialogCopy; onClose: () => void; onConnected: () => void };

/** GOG and Epic: sign in on the store's page, paste the code back. The words are Rust's `CodeDialogCopy`. */
export function CodeDialog({ store, copy, onClose, onConnected }: CodeDialogProps) {
  const api = useApi();
  const [url, setUrl] = useState("");
  const [code, setCode] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => void (mounted.current = false);
  }, []);

  useEffect(() => {
    void api.getStoreLoginUrl(store).then((r) => setUrl(r.url), (e: unknown) => setError(messageOf(e)));
  }, [api, store]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!code.trim()) return;
    setBusy(true);
    setError(null);
    api.connectStore(store, code.trim()).then(
      () => {
        onConnected();
        if (mounted.current) onClose();
      },
      (err: unknown) => {
        setError(messageOf(err));
        setBusy(false);
      },
    );
  };

  return (
    <Dialog title={copy.title} closeLabel={t("Close")} onClose={onClose} className="st-steam">
      <form className="st-steam-form" onSubmit={submit}>
        <p>{copy.step_open}</p>
        <div className="st-copy">
          <input readOnly value={url} aria-label={copy.address_aria} onClick={(e) => e.currentTarget.select()} />
          <Button size="sm" variant="ghost" onClick={() => void api.openStoreLogin(store).catch((err: unknown) => setError(messageOf(err)))}>
            {copy.open_label}
          </Button>
        </div>
        <p>{copy.step_paste}</p>
        <Input label={copy.code_label} value={code} autoComplete="off" onChange={(e) => setCode(e.target.value)} />
        {error && (
          <span role="alert" className="au-error">
            <Icon name="warning-circle" />
            {error}
          </span>
        )}
        <div className="dialog-actions">
          <Button variant="ghost" onClick={onClose}>
            {copy.cancel}
          </Button>
          <Button variant="primary" type="submit" disabled={busy || !code.trim()}>
            {copy.connect}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
