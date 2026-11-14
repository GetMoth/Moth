import { useCallback, useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { UpdateView } from "../bindings/UpdateView";
import { wantSection } from "../screens/settings/target";
import { useInboxItems, useShell, type InboxItem } from "./context";
import { t } from "../i18n/t";

const POLL_MS = 10 * 60_000;

/**
 * v22 frame 09: "Moth 0.4 is ready" is one Needs-you item with Download and Later. Later comes back with the next daily
 * check, at most once a day (the backend remembers it). Also returns the sync-compatibility strip, which has no dismiss.
 */
export function useUpdateInbox(): UpdateView["sync_strip"] {
  const api = useApi();
  const { go } = useShell();
  const [view, setView] = useState<UpdateView | null>(null);

  useEffect(() => {
    let live = true;
    const load = () => api.getUpdateView().then((v) => live && setView(v), () => undefined);
    void load();
    const t = setInterval(() => void load(), POLL_MS);
    return () => {
      live = false;
      clearInterval(t);
    };
  }, [api]);

  const later = useCallback(() => {
    setView((v) => (v ? { ...v, inbox: null } : v));
    void api.deferUpdate().catch(() => undefined);
  }, [api]);

  const inbox = view?.inbox ?? null;
  const items = useMemo<InboxItem[]>(
    () =>
      inbox
        ? [
            {
              id: "update-ready",
              kind: t("Update"),
              icon: "arrows-clockwise",
              title: inbox.title,
              sub: inbox.sub,
              actions: [
                { id: "download", label: inbox.download, icon: "download-simple", primary: true, run: () => (wantSection("about"), go("settings", { tab: "about" })) },
                { id: "later", label: inbox.later, icon: "clock", run: later },
              ],
            },
          ]
        : [],
    [inbox, go, later],
  );
  useInboxItems("update", items);
  return view?.sync_strip ?? null;
}
