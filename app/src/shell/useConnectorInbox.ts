import { useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { ConnectorLine } from "../bindings/ConnectorLine";
import { useInboxItems, useShell, type InboxItem } from "./context";
import { t } from "../i18n/t";
import { sameJson, sharedSettingsView } from "./sharedSettingsView";
import type { SettingsView } from "../bindings/SettingsView";

const POLL_MS = 5 * 60_000;

type Entry = { id: string; line: ConnectorLine };

/**
 * v22 frame 08: a login that ran out, a locked keyring and a store that has not synced for two days each earn one Needs-you
 * item. The buttons are plain: the lit Reconnect belongs to the Settings row. A store this version can't read earns an item
 * with no button: there is nothing to do but update.
 */
export function useConnectorInbox() {
  const api = useApi();
  const { go, revision } = useShell();
  const [entries, setEntries] = useState<Entry[]>([]);

  useEffect(() => {
    let live = true;
    const load = (settings: Promise<SettingsView>) =>
      settings.then(
        (v) => live && setEntries((prev) => sameJson(prev, v.stores.rows.flatMap((r) => (r.line?.inbox ? [{ id: r.id, line: r.line }] : [])))),
        () => undefined,
      );
    void load(sharedSettingsView(api, revision));
    const t = setInterval(() => void (document.hidden ? undefined : load(api.getSettingsView())), POLL_MS);
    return () => {
      live = false;
      clearInterval(t);
    };
  }, [api, revision]);

  const items = useMemo<InboxItem[]>(
    () =>
      entries.flatMap(({ id, line }) =>
        line.inbox
          ? [
              {
                id: `connector-${id}`,
                kind: t("Stores"),
                icon: line.icon ?? "plugs",
                title: line.inbox.title,
                sub: line.inbox.sub,
                actions: line.inbox.action ? [{ id: "open", label: line.inbox.action.label, icon: "arrow-right", run: () => go("settings", { tab: "stores" }) }] : [],
              },
            ]
          : [],
      ),
    [entries, go],
  );
  useInboxItems("connectors", items);
}
