import { useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { SteamSetup } from "../../bindings/SteamSetup";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { KeyDialogView } from "./KeyDialogView";

/**
 * Connect Steam, or change the saved key. Every word comes from `SteamSetup.dialog` (and `note`, the Steam row's warning);
 * only the masked key is ever shown. With `profileFirst` and a profile form in the copy, the dialog opens on the profile
 * name (no key, no sign-in) and offers the key as the other choice; the key form always offers the profile name back.
 */
export function SteamDialog({ note, profileFirst, onClose, onSaved }: { note?: string | null; profileFirst?: boolean; onClose: () => void; onSaved: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [steamId, setSteamId] = useState("");
  const [name, setName] = useState("");
  const [setup, setSetup] = useState<SteamSetup | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [byKey, setByKey] = useState(!profileFirst);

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

  const profile = setup.dialog.profile;
  if (profile && !byKey) {
    const connectProfile = (input: string) => {
      setBusy(true);
      setError(null);
      api.steamConnectProfile(input).then(
        () => onSaved(),
        (err: unknown) => setError(messageOf(err)),
      ).finally(() => setBusy(false));
    };
    return (
      <Dialog title={profile.title} closeLabel="Close" onClose={onClose} className="st-steam">
        <form
          className="st-steam-form"
          onSubmit={(e) => {
            e.preventDefault();
            connectProfile(name.trim());
          }}
        >
          <p>{profile.intro}</p>
          <Input label={profile.label} placeholder={profile.placeholder} value={name} autoComplete="off" spellCheck={false} onChange={(e) => setName(e.target.value)} />
          <div className="st-keyfield-links">
            <button type="button" className="st-link" onClick={() => void api.openLink(profile.find_url).catch((e: unknown) => toast(messageOf(e)))}>
              {profile.find_link}
            </button>
            <button type="button" className="st-link" onClick={() => setByKey(true)}>
              {profile.use_key}
            </button>
          </div>
          {note && <p className="st-note">{note}</p>}
          {error && (
            <span role="alert" className="au-error">
              <Icon name="warning-circle" />
              {error}
            </span>
          )}
          <div className="dialog-actions">
            <Button variant="ghost" onClick={onClose}>
              {profile.close_label}
            </Button>
            <Button variant="primary" type="submit" disabled={busy || !name.trim()}>
              {profile.submit_label}
            </Button>
          </div>
        </form>
      </Dialog>
    );
  }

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
    <KeyDialogView idPrefix="steam" copy={setup.dialog} guide={setup.dialog.guide} guardNote={setup.dialog.guard_note} error={error} busy={busy} onSubmit={submit} onClose={onClose}>
      <Input label={setup.dialog.id_label} value={steamId} inputMode="numeric" autoComplete="off" onChange={(e) => setSteamId(e.target.value)} />
      {profile && (
        <div className="st-keyfield-links">
          <button type="button" className="st-link" onClick={() => setByKey(false)}>
            {profile.use_profile}
          </button>
        </div>
      )}
      {note && <p className="st-note">{note}</p>}
    </KeyDialogView>
  );
}
