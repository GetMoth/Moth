import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import { Button } from "../../components/Button";
import { Input } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";

type Saved = { kind: "loading" } | { kind: "yes" } | { kind: "no" } | { kind: "error"; message: string };

const SGDB_LINK = "https://www.steamgriddb.com/profile/preferences/api";

/** Optional SteamGridDB key: better covers for games the stores have none for. Game names are sent to steamgriddb.com, so it stays off until a key is saved. */
export function SgdbKey({ onChange }: { onChange?: () => void } = {}) {
  const api = useApi();
  const toast = useToast();
  const [saved, setSaved] = useState<Saved>({ kind: "loading" });
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(() => {
    api.getSgdbKeySaved().then(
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
          setKey("");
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
    <div className="st-keyfield" data-testid="sgdb-key-field">
      <p className="st-note">
        {t("SteamGridDB (optional) finds missing covers. With a key, game names are sent to steamgriddb.com.")}
      </p>
      {saved.kind === "error" && <p className="st-note" role="alert">{saved.message}</p>}
      {saved.kind === "yes" ? (
        <div className="st-keyfield-row">
          <span data-row="sgdb-saved">{t("SteamGridDB key saved")}</span>
          <Button size="sm" variant="secondary" disabled={busy} onClick={() => run(api.clearSgdbKey(), t("SteamGridDB key removed"))}>
            {t("Remove key")}
          </Button>
        </div>
      ) : saved.kind === "error" ? null : (
        <div className="st-keyfield-row">
          <div className="st-keyfield-input">
            <Input label={t("SteamGridDB API key")} placeholder={t("Paste your key")} type="password" autoComplete="off" spellCheck={false} value={key} onChange={(e) => setKey(e.target.value)} />
          </div>
          <Button size="sm" variant="secondary" aria-label={t("Save key for SteamGridDB")} disabled={busy || !key.trim() || saved.kind === "loading"} onClick={() => run(api.setSgdbKey(key.trim()), t("SteamGridDB key saved"))}>
            {t("Save key")}
          </Button>
        </div>
      )}
      <div className="st-keyfield-links">
        <button type="button" className="st-link" onClick={() => void api.openLink(SGDB_LINK).catch((e: unknown) => toast(messageOf(e)))}>
          {t("Get a key on steamgriddb.com")}
        </button>
      </div>
    </div>
  );
}
