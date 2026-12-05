import { useEffect, useRef, useState, type FormEvent } from "react";
import { useApi } from "../../api";
import type { SteamProfileCopy } from "../../bindings/SteamProfileCopy";
import type { SteamSetup } from "../../bindings/SteamSetup";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { t } from "../../i18n/t";
import { useTvKeyboard } from "../../pad/useTvKeyboard";
import { useSync } from "../../shell/sync";
import { messageOf } from "../../shell/useUndoable";

type Way = "profile" | "key";

function Ways({ profile, way, onPick }: { profile: SteamProfileCopy; way: Way; onPick: (way: Way) => void }) {
  const ways = [
    { id: "profile" as const, label: profile.way_label, tag: profile.way_tag, sub: profile.way_sub },
    { id: "key" as const, label: profile.key_way_label, tag: null, sub: profile.key_way_sub },
  ];
  return (
    <div className="st-ways" role="radiogroup" aria-label={profile.ways_label}>
      {ways.map((w) => (
        <button key={w.id} type="button" role="radio" aria-checked={way === w.id} className="st-way" onClick={() => onPick(w.id)}>
          <span className="st-way-dot" aria-hidden="true" />
          <span className="st-way-text">
            <span className="st-way-label">
              {w.label}
              {w.tag && <span className="st-way-tag">{w.tag}</span>}
            </span>
            <span className="st-way-sub">{w.sub}</span>
          </span>
        </button>
      ))}
    </div>
  );
}

/**
 * Connect Steam, reconnect it or change the saved key: first run, Settings › Stores and Reconnect all open this one dialog.
 * Every word comes from `SteamSetup.dialog` (and `note`, the Steam row's warning); only the masked key is ever shown.
 */
export function SteamDialog({ note, profileFirst, onClose, onSaved }: { note?: string | null; profileFirst?: boolean; onClose: () => void; onSaved: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [steamId, setSteamId] = useState("");
  const [name, setName] = useState("");
  const [setup, setSetup] = useState<SteamSetup | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [way, setWay] = useState<Way>(profileFirst ? "profile" : "key");
  const keyRef = useRef<HTMLInputElement>(null);
  const sync = useSync();
  const [retry, setRetry] = useState(false);
  const [loads, setLoads] = useState(0);
  const [retried, setRetried] = useState(0);
  const [lastScope, setLastScope] = useState(sync.scope);
  if (lastScope !== sync.scope) {
    setLastScope(sync.scope);
    if (retry && sync.scope === null) {
      setRetry(false);
      setLoads((n) => n + 1);
      setRetried(loads + 1);
    }
  }

  const latest = useRef({ toast, onClose });
  useEffect(() => {
    latest.current = { toast, onClose };
  });
  useEffect(() => {
    const afterRetry = loads > 0 && loads === retried;
    api.getSteamSetup().then(
      (s) => {
        if (afterRetry && !s.dialog.profile?.private) {
          latest.current.onClose();
          return;
        }
        setSetup(s);
        setSteamId(s.steam_id ?? "");
      },
      (e: unknown) => {
        latest.current.toast(messageOf(e));
        latest.current.onClose();
      },
    );
  }, [api, loads, retried]);
  const d = setup?.dialog;
  const kb = useTvKeyboard(keyRef, d?.key_label ?? "", { secret: true });

  if (!setup || !d) return null;

  const profile = d.profile;
  const byProfile = !!profile && way === "profile";
  const privateBox = byProfile ? profile.private : null;
  const open = (url: string) => void api.openLink(url).catch((e: unknown) => toast(messageOf(e)));

  const tryAgain = () => {
    if (sync.scope !== null) return;
    setError(null);
    setRetry(true);
    sync.start("steam");
  };
  const pick = (next: Way) => {
    setWay(next);
    setError(null);
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    if (byProfile) {
      api.steamConnectProfile(name.trim()).then(
        () => onSaved(),
        (err: unknown) => setError(messageOf(err)),
      ).finally(() => setBusy(false));
      return;
    }
    const key = keyRef.current?.value.trim() ?? "";
    if (keyRef.current) keyRef.current.value = "";
    api.setSteamCredentials(key, steamId.trim()).then(
      (done) => {
        setSetup(done);
        setSteamId(done.steam_id ?? "");
        onSaved();
      },
      (err: unknown) => setError(messageOf(err)),
    ).finally(() => setBusy(false));
  };

  const [first, ...rest] = d.guide;
  return (
    <Dialog title={d.title} closeLabel={t("Close")} onClose={onClose} className="st-steam st-steam-ways">
      <form className="st-steam-form" onSubmit={submit}>
        {d.why && (
          <p className="dg-callout" data-testid="steam-why">
            <Icon name="warning-circle" />
            <span>{d.why}</span>
          </p>
        )}
        {!profile && <p>{d.intro}</p>}
        {profile && <Ways profile={profile} way={way} onPick={pick} />}
        {privateBox && (
          <div className="st-private" role="status" data-testid="steam-private" aria-busy={retry}>
            <span className="st-private-text">
              <strong>{privateBox.heading}</strong>
              <span>{privateBox.body}</span>
            </span>
            <span className="st-private-actions">
              <Button variant="secondary" size="sm" onClick={() => open(privateBox.settings_url)}>
                {privateBox.open_settings}
              </Button>
              <Button variant="ghost" size="sm" disabled={sync.scope !== null} onClick={tryAgain}>
                {privateBox.try_again}
              </Button>
            </span>
          </div>
        )}
        {byProfile ? (
          <>
            <Input label={profile.label} placeholder={profile.placeholder} value={name} autoComplete="off" spellCheck={false} onChange={(e) => setName(e.target.value)} />
            <div className="st-keyfield-links">
              <button type="button" className="st-link" onClick={() => open(profile.find_url)}>
                {profile.find_link}
              </button>
            </div>
          </>
        ) : (
          <>
            {d.guard_note && (
              <p className="dg-callout" data-testid="steam-guard">
                <Icon name="device-mobile" />
                <span>{d.guard_note}</span>
              </p>
            )}
            <ol className="dg-steps" data-testid="steam-key-guide">
              {first && (
                <li>
                  <span>{first}</span>
                  <span className="st-copy">
                    <input readOnly value={d.key_page} aria-label={d.key_page_aria} onClick={(e) => e.currentTarget.select()} />
                  </span>
                </li>
              )}
              {rest.map((step) => (
                <li key={step}>{step}</li>
              ))}
            </ol>
            <div className="field m-field">
              <label htmlFor="steam-key">{d.key_label}</label>
              <input id="steam-key" ref={keyRef} className="input" type="password" autoComplete="off" spellCheck={false} {...kb.props} />
              {kb.dialog}
            </div>
            <Input label={d.id_label} value={steamId} inputMode="numeric" autoComplete="off" onChange={(e) => setSteamId(e.target.value)} />
            <div className="st-keyfield-links">
              <button type="button" className="st-link" onClick={() => open(d.find_url)}>
                {d.find_link}
              </button>
            </div>
            {d.saved && (
              <p className="st-steam-saved" role="status">
                <Icon name="check-circle" />
                <span>{d.saved}</span>
              </p>
            )}
          </>
        )}
        {note && <p className="st-note">{note}</p>}
        {error && (
          <span role="alert" className="au-error">
            <Icon name="warning-circle" />
            {error}
          </span>
        )}
        <div className="dialog-actions">
          <Button variant="ghost" onClick={onClose}>
            {byProfile ? profile.close_label : d.close_label}
          </Button>
          <Button variant="primary" type="submit" disabled={busy || (byProfile && !name.trim())}>
            {byProfile ? profile.submit_label : d.submit_label}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
