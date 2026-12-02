import { useCallback, useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { WatcherNotice } from "../bindings/WatcherNotice";
import { useInboxItems, type InboxItem } from "./context";
import { t } from "../i18n/t";

/** How often the shell asks whether recording is still running. */
export const WATCHER_POLL_MS = 15_000;

/** One Needs-you item while Moth is not recording, with a Restart button; it clears when recording is back. */
export function useWatcherInbox() {
  const api = useApi();
  const [notice, setNotice] = useState<WatcherNotice | null>(null);

  useEffect(() => {
    let live = true;
    const ask = () =>
      api.getWatcherNotice().then(
        (n) => live && setNotice(n),
        () => {},
      );
    void ask();
    const timer = setInterval(() => void (document.hidden ? undefined : ask()), WATCHER_POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [api]);

  const restart = useCallback(() => {
    void api.restartWatcher().then(setNotice, () => {});
  }, [api]);

  const items = useMemo<InboxItem[]>(
    () =>
      notice
        ? [
            {
              id: "recording-down",
              kind: t("Recording"),
              icon: "warning-circle",
              title: notice.title,
              sub: notice.sub,
              actions: [{ id: "restart", label: notice.action, icon: "arrow-clockwise", primary: true, run: restart }],
            },
          ]
        : [],
    [notice, restart],
  );

  useInboxItems("recording", items);
}
