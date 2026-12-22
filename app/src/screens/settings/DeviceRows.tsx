import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { SyncStatusView } from "../../bindings/SyncStatusView";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { t } from "../../i18n/t";
import { Icon } from "../../components/Icon";
import { messageOf } from "../../api/errors";
import { ShellContext } from "../../shell/context";
import { DeviceSheet } from "./DeviceSheet";
import { recordSync, useFailedSync } from "./syncOutcome";

/** Settings > Devices: this device and the ones paired, plain state only. A row opens rename and forget; the Sync row opens setup. */
export function useDeviceRows({ syncTitle, onOpenSync }: { syncTitle: string; onOpenSync: () => void }) {
  const api = useApi();
  const revision = useContext(ShellContext)?.revision;
  const [view, setView] = useState<SyncStatusView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [opened, setOpened] = useState<string | null>(null);
  const [forgetting, setForgetting] = useState<string | null>(null);
  const [rotateKey, setRotateKey] = useState(false);
  const issued = useRef(0);
  const applied = useRef(0);
  const take = useCallback((id: number, next: SyncStatusView) => {
    if (id < applied.current) return;
    applied.current = id;
    setError(null);
    setView(next);
  }, []);
  useEffect(() => {
    let live = true;
    const id = ++issued.current;
    api.getSyncStatus().then(
      (v) => live && take(id, v),
      (e: unknown) => live && setError(messageOf(e)),
    );
    return () => {
      live = false;
    };
  }, [api, take, revision]);
  const [syncing, setSyncing] = useState(false);
  const failed = useFailedSync(api);
  const failedText = failed && (failed.thrown ?? (failed.problems.join(" ") || failed.failures.map((f) => f.text).join(" ")));
  const [justSynced, setJustSynced] = useState(false);
  useEffect(() => {
    if (!justSynced) return;
    const timer = setTimeout(() => setJustSynced(false), 4000);
    return () => clearTimeout(timer);
  }, [justSynced]);
  /** Sync now from the Profile page, without opening the Sync page. */
  const syncNow = () => {
    if (syncing) return;
    setSyncing(true);
    setError(null);
    setJustSynced(false);
    api
      .syncDevicesNow()
      .then(
        async (outcome) => {
          recordSync(api, { failures: outcome.failures, problems: outcome.problems, thrown: null });
          setJustSynced(!outcome.problems.length && !outcome.failures.length);
          take(++issued.current, await api.getSyncStatus());
        },
        (e: unknown) => recordSync(api, { failures: [], problems: [], thrown: messageOf(e) }),
      )
      .catch((e: unknown) => setError(messageOf(e)))
      .finally(() => setSyncing(false));
  };
  const rename = (device: string, name: string) => api.renameSyncDevice(device, name).then((v) => (take(++issued.current, v), null), (e: unknown) => messageOf(e));
  const open = view?.devices.find((d) => d.id === opened) ?? null;
  const forget = view?.devices.find((d) => d.id === forgetting) ?? null;
  const closeForget = () => {
    setForgetting(null);
    setRotateKey(false);
  };
  return { view, error: error ?? failedText, rows: view && (
    <>
      {view.devices.map((d) => (
        <button key={d.id} type="button" className="st-row st-device ss-device" data-state={d.state} disabled={d.this_device} onClick={() => setOpened(d.id)}>
          <span className="st-tile">
            <Icon name={d.icon} size={18} />
          </span>
          <span className="st-row-text">
            <span className="st-row-label">{d.name}</span>
            <span className="st-row-sub">{d.sub}</span>
          </span>
          <span className="ss-chip" data-tone={d.chip.tone === "late" ? undefined : d.chip.tone}>
            {d.chip.label}
          </span>
        </button>
      ))}
      {open && !forgetting && <DeviceSheet key={open.id} device={open} onClose={() => setOpened(null)} onRename={(name) => rename(open.id, name)} onForget={() => { setRotateKey(false); setForgetting(open.id); }} />}
      {forget?.forget && (
        <Dialog
          title={forget.forget.title}
          onClose={closeForget}
          actions={
            <>
              <Button variant="ghost" onClick={closeForget}>
                {forget.forget.cancel}
              </Button>
              <Button
                variant="secondary"
                onClick={() => {
                  const shouldRotate = rotateKey;
                  closeForget();
                  setOpened(null);
                  api.forgetSyncDevice(forget.id, shouldRotate).then(
                    (v) => take(++issued.current, v),
                    (e: unknown) => setError(messageOf(e)),
                  );
                }}
              >
                {forget.forget.confirm}
              </Button>
            </>
          }
        >
          <p className="rp-intro">{forget.forget.text}</p>
          <label className="st-forget-rotate">
            <input type="checkbox" checked={rotateKey} onChange={(e) => setRotateKey(e.target.checked)} />
            <span className="st-forget-rotate-text">
              <span className="st-forget-rotate-label">{t("Also change sync code")}</span>
              <span className="st-forget-rotate-hint">{t("Use this if the device was lost or sold. Your other devices will need the new code.")}</span>
            </span>
          </label>
        </Dialog>
      )}
    </>
  ), summary: view && (
    <>
      <div className="st-row st-device ss-device ss-sync-now" data-state={failed && view.status === "ok" ? "farBehind" : view.status}>
        <span className="st-tile">
          <Icon name="arrows-clockwise" size={18} />
        </span>
        <span className="st-row-text">
          <span className="st-row-label">{failed && view.status === "ok" ? t("The last sync had problems") : view.title}</span>
          <span className="st-row-sub" role="status">
            {justSynced ? t("Synced just now") : view.sub}
          </span>
        </span>
        <Button size="sm" variant="secondary" icon="arrows-clockwise" disabled={!view.sync_now_enabled || syncing} aria-busy={syncing} onClick={syncNow}>
          {view.sync_now_label}
        </Button>
      </div>
      <button type="button" className="st-row st-drow" aria-label={`${syncTitle}: ${t("How devices sync")}`} onClick={onOpenSync}>
        <span className="st-row-text">
          <span className="st-row-label">{t("How devices sync")}</span>
        </span>
        <Icon name="caret-right" size={16} />
      </button>
    </>
  ) };
}
