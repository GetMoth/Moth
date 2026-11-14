import { useState, type ReactNode } from "react";
import { useApi } from "../../api";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Input } from "../../components/Input";
import type { SyncSetup } from "./useSyncSetup";
import { t } from "../../i18n/t";

function Row({ label, sub, children }: { label: string; sub?: ReactNode; children?: ReactNode }) {
  return (
    <div className="st-row">
      <span className="st-row-text">
        <span className="st-row-label">{label}</span>
        {sub && <span className="st-row-sub">{sub}</span>}
      </span>
      {children}
    </div>
  );
}

export function KeyRows({ setup }: { setup: SyncSetup }) {
  const { run, busy } = setup;
  const api = useApi();
  const [code, setCode] = useState<string | null>(null);
  const [typed, setTyped] = useState("");
  const [used, setUsed] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const replaceKey = () => {
    setConfirming(false);
    void run(() => api.enterSyncCode(typed.trim()).then(() => true)).then((ok) => {
      if (ok) {
        setTyped("");
        setUsed(true);
        setCode(null);
      }
    });
  };
  return (
    <>
      <Row label={t("Key code")} sub={t("Type this on your other device so it can read what this one writes.")}>
        {code === null ? (
          <Button size="sm" variant="secondary" icon="key" disabled={busy} onClick={() => void run(() => api.showSyncCode()).then((c) => c && setCode(c))}>
            {t("Show code")}
          </Button>
        ) : (
          <Button size="sm" variant="ghost" onClick={() => setCode(null)}>
            {t("Hide")}
          </Button>
        )}
      </Row>
      {code !== null && (
        <div className="st-row">
          <code aria-label={t("Key code")} data-testid="sync-code">
            {code}
          </code>
        </div>
      )}
      <Row label={t("Use another device's code")} sub={used ? t("Done. This device now uses that key.") : t("This replaces the key on this device. Events written under the old key stay readable only on devices that still hold it.")}>
        <span className="st-row-actions">
          <Input aria-label={t("Key code from the other device")} placeholder={t("Key code")} value={typed} onChange={(e) => setTyped(e.target.value)} autoComplete="off" spellCheck={false} />
          <Button
            size="sm"
            variant="secondary"
            disabled={!typed.trim() || busy}
            onClick={() => setConfirming(true)}
          >
            {t("Use code")}
          </Button>
        </span>
      </Row>
      {confirming && (
        <Dialog
          title={t("Replace this device's key?")}
          onClose={() => setConfirming(false)}
          actions={
            <>
              <Button variant="ghost" onClick={() => setConfirming(false)}>
                {t("Keep my key")}
              </Button>
              <Button variant="primary" onClick={replaceKey}>
                {t("Replace key")}
              </Button>
            </>
          }
        >
          <p>{t("This device will read and write with the other device's key. What was written under the old key stays readable only on devices that still hold it.")}</p>
        </Dialog>
      )}
    </>
  );
}

export function PeerRows({ setup }: { setup: SyncSetup }) {
  const api = useApi();
  const { view, apply, busy } = setup;
  const [address, setAddress] = useState("");
  if (!view) return null;
  return (
    <>
      {view.lan_peers.map((peer) => (
        <Row key={peer} label={peer}>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void apply(() => api.setSyncNetwork(view.lan_listening, view.lan_peers.filter((p) => p !== peer)))}>
            {t("Remove")}
          </Button>
        </Row>
      ))}
      <Row label={t("Add a computer")}>
        <span className="st-row-actions">
          <Input aria-label={t("Address of the other computer")} placeholder={t("192.168.1.20 or my-pc:47210")} value={address} onChange={(e) => setAddress(e.target.value)} autoComplete="off" spellCheck={false} />
          <Button
            size="sm"
            variant="secondary"
            disabled={!address.trim() || busy}
            onClick={() => void apply(() => api.setSyncNetwork(view.lan_listening, [...view.lan_peers, address.trim()])).then((ok) => ok && setAddress(""))}
          >
            {t("Add")}
          </Button>
        </span>
      </Row>
    </>
  );
}

export function DriveRow({ setup }: { setup: SyncSetup }) {
  const api = useApi();
  const { view, apply, busy } = setup;
  if (!view?.drive_available) return null;
  return (
    <Row label="Google Drive" sub={view.drive_connected ? t("Connected. Moth keeps encrypted files in its own hidden Drive folder and can't see anything else.") : view.drive_locked ? t("Unlock your keychain") : t("Sign in with Google. Moth only gets a hidden folder of its own.")}>
      {view.drive_connected ? (
        <Button size="sm" variant="ghost" disabled={busy} onClick={() => void apply(() => api.disconnectDrive())}>
          {t("Disconnect")}
        </Button>
      ) : (
        <Button size="sm" variant="secondary" disabled={busy} onClick={() => void apply(() => api.connectDrive())}>
          {t("Sign in")}
        </Button>
      )}
    </Row>
  );
}

export function SetupNote({ setup }: { setup: SyncSetup }) {
  if (!setup.note) return null;
  return (
    <p role={setup.note.bad ? "alert" : "status"} className="st-row-sub">
      {setup.note.text}
    </p>
  );
}
