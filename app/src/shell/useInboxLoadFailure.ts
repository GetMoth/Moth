import { useCallback, useMemo, useState } from "react";
import { useInboxItems, type InboxItem } from "./context";
import { t } from "../i18n/t";

/**
 * A source that could not load must not look like "No decisions". Registers one information row with a Retry; `tries`
 * belongs in the source's load-effect dependencies so Retry reloads it.
 */
export function useInboxLoadFailure(key: string, title: string) {
  const [failed, setFailed] = useState(false);
  const [tries, setTries] = useState(0);
  const retry = useCallback(() => {
    setFailed(false);
    setTries((t) => t + 1);
  }, []);
  const items = useMemo<InboxItem[]>(
    () =>
      failed
        ? [
            {
              id: `load-failed:${key}`,
              kind: t("Couldn't load"),
              icon: "warning",
              title,
              sub: t("It may be offline or busy."),
              info: true,
              labelled: true,
              actions: [{ id: "retry", label: t("Try again"), run: retry }],
            },
          ]
        : [],
    [failed, key, title, retry],
  );
  useInboxItems(`${key}-failed`, items);
  return { setFailed, tries };
}
