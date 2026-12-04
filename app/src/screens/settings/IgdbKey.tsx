import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import { Button } from "../../components/Button";
import { Input } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";

type Saved = { kind: "loading" } | { kind: "yes" } | { kind: "no" } | { kind: "error"; message: string };

export const TWITCH_LINK = "https://dev.twitch.tv/console/apps";

/** Optional Twitch developer key for IGDB: game lengths for games HowLongToBeat has none for. Game names are sent to igdb.com, so it stays off until a key is saved. Laid out like `SgdbKey`. */
export function IgdbKey({ onChange }: { onChange?: () => void } = {}) {
  const api = useApi();
  const toast = useToast();
  const [saved, setSaved] = useState<Saved>({ kind: "loading" });
  const [clientId, setClientId] = useState("");
  const [secret, setSecret] = useState("");
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(() => {
    api.getIgdbKeySaved().then(
      (yes) => setSaved({ kind: yes ? "yes" : "no" }),
      (e: unknown) => setSaved({ kind: "error", message: messageOf(e) }),
    );
  }, [api]);
  useEffect(refresh, [refresh]);

  const run = (job: Promise<boolean>, done: string) => {
    setBusy(true);
    job
      .then(
        () => {
          setClientId("");
          setSecret("");
          toast(done);
        },
        (e: unknown) => toast(messageOf(e)),
      )
      .finally(() => {
        setBusy(false);
        refresh();
        onChange?.();
      });
  };

  return (
    <div className="st-keyfield" data-testid="igdb-key-field">
      <p className="st-note">{t("IGDB (optional) fills in game lengths HowLongToBeat lacks. With a Twitch Client ID and Secret, those games' names go to igdb.com. Without them, nothing is sent.")}</p>
      {saved.kind === "error" && (
        <p className="st-note" role="alert">
          {saved.message}
        </p>
      )}
      {saved.kind === "yes" ? (
        <div className="st-keyfield-row">
          <span data-row="igdb-saved">{t("IGDB key saved")}</span>
          <Button size="sm" variant="secondary" disabled={busy} onClick={() => run(api.clearIgdbKey(), t("IGDB key removed"))}>
            {t("Remove key")}
          </Button>
        </div>
      ) : saved.kind === "error" ? null : (
        <div className="st-keyfield-row">
          <div className="st-keyfield-input">
            <Input label={t("Twitch Client ID")} placeholder={t("Paste your key")} autoComplete="off" spellCheck={false} value={clientId} onChange={(e) => setClientId(e.target.value)} />
          </div>
          <div className="st-keyfield-input">
            <Input label={t("Twitch Client Secret")} placeholder={t("Paste your key")} type="password" autoComplete="off" spellCheck={false} value={secret} onChange={(e) => setSecret(e.target.value)} />
          </div>
          <Button size="sm" variant="secondary" aria-label={t("Save key for IGDB")} disabled={busy || !clientId.trim() || !secret.trim() || saved.kind === "loading"} onClick={() => run(api.setIgdbKey(clientId.trim(), secret.trim()), t("IGDB key saved"))}>
            {t("Save key")}
          </Button>
        </div>
      )}
      <div className="st-keyfield-links">
        <button type="button" className="st-link" onClick={() => void api.openLink(TWITCH_LINK).catch((e: unknown) => toast(messageOf(e)))}>
          {t("Get a key on dev.twitch.tv")}
        </button>
      </div>
    </div>
  );
}
