import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { SyncStatusView } from "../../bindings/SyncStatusView";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { messageOf } from "../../api/errors";
import { ShellContext } from "../../shell/context";
import { DeviceSheet } from "./DeviceSheet";

/** Settings > Devices: this device and the ones paired, plain state only. A row opens rename and forget; the Sync row opens setup. */
export function useDeviceRows({ syncTitle, onOpenSync }: { syncTitle: string; onOpenSync: () => void }) {
  const api = useApi();
  const revision = useContext(ShellContext)?.revision;
  const [view, setView] = useState<SyncStatusView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [opened, setOpened] = useState<string | null>(null);
  const [forgetting, setForgetting] = useState<string | null>(null);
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
  const rename = (device: string, name: string) => api.renameSyncDevice(device, name).then((v) => (take(++issued.current, v), null), (e: unknown) => messageOf(e));
  const open = view?.devices.find((d) => d.id === opened) ?? null;
  const forget = view?.devices.find((d) => d.id === forgetting) ?? null;
  return { view, error, rows: view && (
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
      {open && !forgetting && <DeviceSheet key={open.id} device={open} onClose={() => setOpened(null)} onRename={(name) => rename(open.id, name)} onForget={() => setForgetting(open.id)} />}
      {forget?.forget && (
        <Dialog
          title={forget.forget.title}
          onClose={() => setForgetting(null)}
          actions={
            <>
              <Button variant="ghost" onClick={() => setForgetting(null)}>
                {forget.forget.cancel}
              </Button>
              <Button
                variant="secondary"
                onClick={() => {
                  setForgetting(null);
                  setOpened(null);
                  api.forgetSyncDevice(forget.id).then((v) => take(++issued.current, v), (e: unknown) => setError(messageOf(e)));
                }}
              >
                {forget.forget.confirm}
              </Button>
            </>
          }
        >
          <p className="rp-intro">{forget.forget.text}</p>
        </Dialog>
      )}
    </>
  ), summary: view && (
    <button type="button" className="st-row st-device ss-device" aria-label={`${syncTitle}: ${view.title}`} onClick={onOpenSync}>
      <span className="st-tile">
        <Icon name="arrows-clockwise" size={18} />
      </span>
      <span className="st-row-text">
        <span className="st-row-label">{view.title}</span>
        <span className="st-row-sub">{view.sub}</span>
      </span>
      <Icon name="caret-right" size={16} />
    </button>
  ) };
}
