import { useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { HltbNotice } from "../bindings/HltbNotice";
import { wantSection } from "../screens/settings/target";
import { useInboxItems, useShell, type InboxItem } from "./context";
import { t } from "../i18n/t";

const POLL_MS = 10 * 60_000;

/** One Notifications item while game lengths can't be fetched; Rust clears it when a later run works, so this only asks. */
export function useHltbInbox() {
  const api = useApi();
  const { go, revision } = useShell();
  const [notice, setNotice] = useState<HltbNotice | null>(null);

  useEffect(() => {
    let live = true;
    const load = () =>
      api.getHltbNotice().then(
        (n) => live && setNotice(n),
        () => undefined,
      );
    void load();
    const timer = setInterval(() => void (document.hidden ? undefined : load()), POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [api, revision]);

  const items = useMemo<InboxItem[]>(
    () =>
      notice
        ? [
            {
              id: "hltb-lengths",
              kind: t("Game lengths"),
              icon: "hourglass-medium",
              title: notice.title,
              sub: notice.sub,
              actions: [{ id: "igdb", label: t("Open Extra sources"), icon: "arrow-right", run: () => (wantSection("igdb"), go("settings", { tab: "stores" })) }],
            },
          ]
        : [],
    [notice, go],
  );
  useInboxItems("hltb", items);
}
