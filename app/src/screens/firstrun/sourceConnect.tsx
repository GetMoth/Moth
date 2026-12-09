import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { FirstRunSourceTile } from "../../bindings/FirstRunSourceTile";
import type { LineActionKind } from "../../bindings/LineActionKind";
import type { StoreRow } from "../../bindings/StoreRow";
import { useToast } from "../../components/toast-context";
import { usePad } from "../../pad/padContext";
import { messageOf } from "../../shell/useUndoable";
import { ApiKeyDialog } from "../settings/ApiKeyDialog";
import { CodeDialog } from "../settings/CodeDialog";
import { ConfirmDialog } from "../settings/ConfirmDialog";
import { ExperimentalConnectDialog } from "../settings/ExperimentalRows";
import { LoginWindowFlow } from "../settings/LoginWindowFlow";
import { SteamDialog } from "../settings/SteamDialog";
import { t } from "../../i18n/t";

export const EXPERIMENTAL_CONNECTORS: readonly string[] = ["playstation", "nintendo"];
const LIVE = new Set(["connected", "syncing", "last_synced"]);

export const isLive = (tile: FirstRunSourceTile): boolean => LIVE.has(tile.state);

/** Whether the machine thinks it has a network. Only a hint: a store that cannot be reached still says so itself. */
export function useOnline(): boolean {
  const [online, setOnline] = useState(() => (typeof navigator === "undefined" ? true : navigator.onLine));
  useEffect(() => {
    const up = () => setOnline(true);
    const down = () => setOnline(false);
    window.addEventListener("online", up);
    window.addEventListener("offline", down);
    return () => {
      window.removeEventListener("online", up);
      window.removeEventListener("offline", down);
    };
  }, []);
  return online;
}

/** A controller is the last thing the person touched: Disconnect is not offered there. */
export function useController(): boolean {
  const pad = usePad();
  return pad.active || pad.lastInput === "pad";
}

type Options = { onConnected: (id: string) => void; onChanged: () => void };

/**
 * Every connect flow except Steam's: GOG and Epic open Moth's own sign-in window (or ask for a pasted code), itch.io and Xbox
 * ask for a key, PlayStation and Nintendo go through the unofficial dialog after the Experimental switch is turned on.
 * Disconnect never deletes and has no Undo: the toast says what stayed.
 */
export function useSourceConnect({ onConnected, onChanged }: Options) {
  const api = useApi();
  const toast = useToast();
  const [connecting, setConnecting] = useState<StoreRow | null>(null);
  const [paste, setPaste] = useState(false);
  const [experimental, setExperimental] = useState<string | null>(null);
  const [blocked, setBlocked] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState<string | null>(null);
  const [leaving, setLeaving] = useState<FirstRunSourceTile | null>(null);

  const close = useCallback(() => {
    setConnecting(null);
    setPaste(false);
    setExperimental(null);
  }, []);
  const openId = useRef<string | null>(null);
  const openNow = connecting?.id ?? experimental;
  useEffect(() => {
    openId.current = openNow;
  }, [openNow]);
  const done = useCallback(
    (id: string) => {
      if (openId.current === id) close();
      onConnected(id);
      onChanged();
    },
    [close, onConnected, onChanged],
  );

  const connect = (tile: FirstRunSourceTile) => {
    if (EXPERIMENTAL_CONNECTORS.includes(tile.id)) {
      api
        .getExperimental()
        .then((v) => (v.on ? undefined : api.setExperimental(true)))
        .then(() => setExperimental(tile.id), (e: unknown) => toast(messageOf(e)));
      return;
    }
    api.getSettingsView().then(
      (v) => {
        const row = v.stores.rows.find((r) => r.id === tile.id);
        if (row?.connect_flow) setConnecting(row);
        else toast(row?.sub ?? tile.status);
      },
      (e: unknown) => toast(messageOf(e)),
    );
  };

  const leave = (tile: FirstRunSourceTile) => {
    setBusy(tile.id);
    const run = EXPERIMENTAL_CONNECTORS.includes(tile.id) ? api.disconnectExperimental(tile.id) : api.disconnectStore(tile.id as "steam" | "gog" | "epic" | "itch" | "xbox");
    run.then(
      () => {
        toast(tile.disconnect_toast);
        onChanged();
      },
      (e: unknown) => toast(messageOf(e)),
    ).finally(() => setBusy(null));
  };

  const turnOff = (tile: FirstRunSourceTile, off: boolean) => {
    setBusy(tile.id);
    api
      .setConnectorOff(tile.id, off)
      .then(onChanged, (e: unknown) => toast(messageOf(e)))
      .finally(() => setBusy(null));
  };

  const markBlocked = useCallback((id: string) => setBlocked((s) => new Set(s).add(id)), []);
  const flow = connecting?.connect_flow;
  const waiting = connecting && flow === "login_window" && !paste ? connecting : null;

  const dialogs = (
    <>
      {connecting && flow === "login_window" && !paste && connecting.login_window && (
        <LoginWindowFlow
          store={connecting.id}
          copy={connecting.login_window}
          onClose={close}
          onConnected={() => done(connecting.id)}
          onFallback={() => setPaste(true)}
        />
      )}
      {connecting && (flow === "steam_keys" || flow === "steam_profile") && <SteamDialog profileFirst={flow === "steam_profile"} onClose={close} onSaved={() => done(connecting.id)} />}
      {connecting && flow === "api_key" && <ApiKeyDialog store={connecting.id} onClose={close} onSaved={() => done(connecting.id)} />}
      {connecting && (flow === "code_paste" || (flow === "login_window" && paste)) && connecting.code_dialog && (
        <CodeDialog store={connecting.id} copy={connecting.code_dialog} onClose={close} onConnected={() => done(connecting.id)} />
      )}
      {leaving && (
        <ConfirmDialog title={t("Disconnect {}?", leaving.name)} confirm={t("Disconnect")} onClose={() => setLeaving(null)} onConfirm={() => leave(leaving)}>
          <p>{t("Your library and recorded sessions stay.")}</p>
        </ConfirmDialog>
      )}
      {experimental && (
        <ExperimentalConnectDialog
          id={experimental}
          onClose={close}
          onConnected={() => {
            onConnected(experimental);
            onChanged();
          }}
        />
      )}
    </>
  );

  return { connect, disconnect: setLeaving, turnOff, busy, blocked, markBlocked, waiting, cancelWaiting: close, dialogs, closeFlow: close, done };
}

export type SourceConnect = ReturnType<typeof useSourceConnect>;

export function onLineAction(tile: FirstRunSourceTile, kind: LineActionKind, connect: SourceConnect) {
  if (kind === "cancel") connect.cancelWaiting();
  else connect.connect(tile);
}
