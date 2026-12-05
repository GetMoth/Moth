import { useState } from "react";
import { useApi } from "../../api";
import type { KeyField } from "../../bindings/KeyField";
import { Button } from "../../components/Button";
import { Input } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";

/** The Steam Web API key, always visible inside the connected Steam row (v22 frame 10). */
export function SteamKeyField({ field, onSaved }: { field: KeyField; onSaved: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);

  const saveKey = () => {
    setBusy(true);
    api
      .getSteamSetup()
      .then((setup) => api.setSteamCredentials(key.trim(), setup.steam_id ?? ""))
      .then(
        () => {
          setKey("");
          toast(t("Steam key saved"));
          onSaved();
        },
        (e: unknown) => toast(messageOf(e)),
      )
      .finally(() => setBusy(false));
  };

  return (
    <div className="st-keyfield" data-testid="steam-key-field">
      <div className="st-keyfield-row">
        <div className="st-keyfield-input">
          <Input label={field.label} placeholder={field.saved ? t("Saved. Paste a new key to replace it.") : field.placeholder} type="password" autoComplete="off" spellCheck={false} value={key} onChange={(e) => setKey(e.target.value)} hint={field.hint} />
          {(field.saved || field.tag) && <span className="st-keyfield-tag">{field.saved ? t("Saved") : field.tag}</span>}
        </div>
        <Button size="sm" variant="secondary" disabled={busy || !key.trim()} onClick={saveKey}>
          {field.save_label}
        </Button>
      </div>
      <div className="st-keyfield-links">
        <button type="button" className="st-link" onClick={() => void api.openLink(field.link_url).catch((e: unknown) => toast(messageOf(e)))}>
          {field.link_label}
        </button>
      </div>
    </div>
  );
}
