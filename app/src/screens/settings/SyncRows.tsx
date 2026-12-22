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

export function KeyRows({ setup, onKeyChanged }: { setup: SyncSetup; onKeyChanged?: () => void }) {
  const { run, busy } = setup;
  const api = useApi();
  const [code, setCode] = useState<string | null>(null);
  const [typed, setTyped] = useState("");
  const [used, setUsed] = useState(false);
  const [rotated, setRotated] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [confirmingRotate, setConfirmingRotate] = useState(false);
  const replaceKey = () => {
    setConfirming(false);
    void run(() => api.enterSyncCode(typed.trim()).then(() => true)).then((ok) => {
      if (ok) {
        setTyped("");
        setUsed(true);
        setRotated(false);
        setCode(null);
        onKeyChanged?.();
      }
    });
  };
  const rotateKey = () => {
    setConfirmingRotate(false);
    void run(() => api.rotateSyncCode()).then((next) => {
      if (next) {
        setCode(next);
        setRotated(true);
        setUsed(false);
        onKeyChanged?.();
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
      <Row label={t("Change sync code")} sub={rotated ? t("Done. Enter the new code on your other devices.") : t("Makes a new code for this device so a lost or removed device can no longer sync with it.")}>
        <Button size="sm" variant="secondary" icon="arrows-clockwise" disabled={busy} onClick={() => setConfirmingRotate(true)}>
          {t("New code")}
        </Button>
      </Row>
      <Row label={t("Use another device's code")} sub={used ? t("Done. This device now uses that key.") : t("Replaces this device's key. Data written under the old key stays readable only on devices that hold it.")}>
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
              <Button variant="ghost" autoFocus onClick={() => setConfirming(false)}>
                {t("Keep my key")}
              </Button>
              <Button variant="primary" onClick={replaceKey}>
                {t("Replace key")}
              </Button>
            </>
          }
        >
          <p>{t("This device will use the other device's key. Data written under the old key stays readable only on devices that hold it.")}</p>
        </Dialog>
      )}
      {confirmingRotate && (
        <Dialog
          title={t("Change this device's sync code?")}
          onClose={() => setConfirmingRotate(false)}
          actions={
            <>
              <Button variant="ghost" autoFocus onClick={() => setConfirmingRotate(false)}>
                {t("Keep my key")}
              </Button>
              <Button variant="primary" onClick={rotateKey}>
                {t("Change sync code")}
              </Button>
            </>
          }
        >
          <p>{t("This device will get a new code. Your other devices will stop syncing with it until you enter the new code on them.")}</p>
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
    <Row label="Google Drive" sub={view.drive_connected ? t("Connected. Moth can access only its own encrypted Drive folder.") : view.drive_locked ? t("Unlock your keyring") : t("Sign in with Google. Moth only gets its own hidden folder.")}>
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
