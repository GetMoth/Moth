import { useCallback, useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import { useToast } from "../components/toast-context";
import { messageOf } from "../api/errors";
import { useInboxItems, type InboxItem } from "./context";
import { t } from "../i18n/t";

/** One Needs-you item after the installed app's first launch copied data from an older folder; dismissing clears it for good. */
export function useDataCopyInbox() {
  const api = useApi();
  const toast = useToast();
  const [from, setFrom] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api.getDataCopyNotice().then(
      (path) => live && setFrom(path),
      () => live && setFrom(null),
    );
    return () => {
      live = false;
    };
  }, [api]);

  const dismiss = useCallback(() => {
    setFrom(null);
    api.dismissDataCopyNotice().catch((e: unknown) => {
      toast(messageOf(e));
      api.getDataCopyNotice().then(setFrom, () => {});
    });
  }, [api, toast]);

  const items = useMemo<InboxItem[]>(
    () =>
      from
        ? [
            {
              id: "data-copied",
              kind: t("Your data"),
              icon: "folder-open",
              title: t("Moth copied your data from {}", from),
              sub: t("The original folder is untouched and stays as your backup."),
              actions: [{ id: "dismiss", label: t("Got it"), icon: "check", primary: true, run: dismiss }],
            },
          ]
        : [],
    [from, dismiss],
  );

  useInboxItems("data-copy", items);
}
