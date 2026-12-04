import { useEffect, useState, type FormEvent } from "react";
import { useApi } from "../api";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Icon } from "../components/Icon";
import { Input } from "../components/Input";
import { useToast } from "../components/toast-context";
import { t } from "../i18n/t";
import { TWITCH_LINK } from "../screens/settings/IgdbKey";
import { useShell } from "../shell/context";
import { messageOf } from "../shell/useUndoable";

const REDIRECT = "http://localhost";

/** The address to type stays the same in every language, so it is shown as code wherever the translation puts it. */
function withCode(text: string, code: string) {
  const at = text.indexOf(code);
  if (at < 0) return text;
  return (
    <>
      {text.slice(0, at)}
      <code className="ln-code">{code}</code>
      {text.slice(at + code.length)}
    </>
  );
}

/** "Add an IGDB key": the steps to get a free Twitch key, its two fields and what is sent. Opened from a card with no length, Plan's queue line and the lengths notification. Saves like Settings › Prices & covers › IGDB. */
export function IgdbKeyDialog({ onClose }: { onClose: () => void }) {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision } = useShell();
  const [clientId, setClientId] = useState("");
  const [secret, setSecret] = useState("");
  const [saved, setSaved] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api.getIgdbKeySaved().then(
      (yes) => live && setSaved(yes),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    api.setIgdbKey(clientId.trim(), secret.trim()).then(
      () => {
        toast(t("IGDB key saved"));
        bumpRevision();
        onClose();
      },
      (err: unknown) => {
        setError(messageOf(err));
        setBusy(false);
      },
    );
  };

  return (
    <Dialog title={t("Add an IGDB key")} closeLabel={t("Close")} onClose={onClose} className="st-steam ln-dialog">
      <form className="st-steam-form" onSubmit={submit}>
        <p>{t("Moth uses IGDB when HowLongToBeat refuses. The key is free and comes from Twitch, which owns IGDB.")}</p>
        <p className="ln-callout">
          <Icon name="device-mobile" />
          <span>{t("Twitch asks for two-factor sign-in. Any authenticator app on your phone works.")}</span>
        </p>
        <ol className="ln-steps" data-testid="igdb-steps">
          <li>
            <span>{t("Sign in to the Twitch developer console.")}</span>
            <Button size="sm" variant="secondary" icon="arrow-up-right" onClick={() => void api.openLink(TWITCH_LINK).catch((err: unknown) => toast(messageOf(err)))}>
              {t("Open dev.twitch.tv")}
            </Button>
          </li>
          <li>
            <span>{withCode(t("Click Register Your Application. Any name works. For the redirect address type http://localhost, pick Application Integration, then Create."), REDIRECT)}</span>
          </li>
          <li>{t("Open Manage and copy the Client ID.")}</li>
          <li>{t("Click New Secret and copy the secret.")}</li>
          <li>{t("Paste both here.")}</li>
        </ol>
        {saved && (
          <p className="st-steam-saved" role="status">
            <Icon name="check-circle" />
            <span>{t("IGDB key saved")}</span>
          </p>
        )}
        <Input label={t("Client ID")} placeholder={t("Paste the Client ID")} autoComplete="off" spellCheck={false} value={clientId} onChange={(e) => setClientId(e.target.value)} />
        <Input label={t("Client Secret")} placeholder={t("Paste the secret")} type="password" autoComplete="off" spellCheck={false} value={secret} onChange={(e) => setSecret(e.target.value)} />
        <p className="st-note">{t("Only the names of games with no length go to igdb.com. Without a key, nothing is sent.")}</p>
        {error && (
          <span role="alert" className="au-error">
            <Icon name="warning-circle" />
            {error}
          </span>
        )}
        <div className="dialog-actions">
          <Button variant="ghost" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button variant="primary" type="submit" disabled={busy || !clientId.trim() || !secret.trim()}>
            {t("Save key")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
