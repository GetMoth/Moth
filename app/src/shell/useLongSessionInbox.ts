import { useCallback, useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { LongSession } from "../bindings/LongSession";
import { useToast } from "../components/toast-context";
import { messageOf } from "../api/errors";
import { useInboxItems, useShell, type InboxItem } from "./context";
import { t } from "../i18n/t";

/** "Was all of that play?" (Phase 12g): one Needs-you item per recorded session far longer than usual. */
export function useLongSessionInbox() {
  const api = useApi();
  const toast = useToast();
  const { revision, go } = useShell();
  const [long, setLong] = useState<LongSession[]>([]);

  useEffect(() => {
    let live = true;
    api.getLongSessions().then(
      (l) => live && setLong(l),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [api, revision]);

  const keep = useCallback(
    (id: number) => {
      setLong((l) => l.filter((s) => s.id !== id));
      api.keepLongSession(id).catch((e: unknown) => {
        toast(messageOf(e));
        api.getLongSessions().then(setLong, () => {});
      });
    },
    [api, toast],
  );

  const items = useMemo<InboxItem[]>(
    () =>
      long.map((s) => ({
        id: `long-${s.id}`,
        kind: t("Long session"),
        icon: "hourglass",
        title: s.title,
        sub: s.sub,
        actions: [
          { id: "review", label: s.review, icon: "pencil-simple", primary: true, run: () => go("year", { tab: "time" }) },
          { id: "keep", label: s.keep, icon: "check", run: () => keep(s.id) },
        ],
      })),
    [long, keep, go],
  );

  useInboxItems("long-sessions", items);
}
