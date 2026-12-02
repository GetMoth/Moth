import { useEffect, useState } from "react";
import { useApi } from "../../api";
import { useShell } from "../../shell/context";

/** Whether any store is connected, from the Settings view's store rows; null until it answers. */
export function useStoreConnected(): boolean | null {
  const api = useApi();
  const { revision } = useShell();
  const [connected, setConnected] = useState<boolean | null>(null);
  useEffect(() => {
    let live = true;
    api.getSettingsView().then(
      (v) => live && setConnected(v.stores.rows.some((r) => r.connected)),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, revision]);
  return connected;
}
