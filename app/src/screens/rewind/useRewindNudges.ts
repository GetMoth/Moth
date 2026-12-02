import { useCallback, useEffect, useMemo, useState } from "react";
import { useApi } from "../../api";
import type { RewindNudge } from "../../bindings/RewindNudge";
import { useInboxItems, useShell, type InboxItem } from "../../shell/context";

/** Needs-you items for a month that just ended: read on start and whenever the day changes. */
export function useRewindNudges() {
  const api = useApi();
  const { openRewind, inbox } = useShell();
  const hide = inbox.hide;
  const [nudges, setNudges] = useState<RewindNudge[]>([]);

  const load = useCallback(() => {
    api.getRewindNudges().then(setNudges, () => setNudges([]));
  }, [api]);

  useEffect(() => {
    load();
    return api.onDayChanged(load);
  }, [api, load]);

  const items = useMemo<InboxItem[]>(
    () =>
      nudges.map((n) => ({
        id: n.key,
        kind: n.kind_label,
        icon: "film-reel",
        title: n.title,
        sub: n.line,
        actions: [
          {
            id: "dismiss",
            label: n.dismiss_label,
            icon: "x",
            run: () => void api.dismissRewindNudge(n.key).then(load, load),
          },
          {
            id: "play",
            label: n.action_label,
            icon: "play",
            primary: true,
            run: () => {
              hide();
              openRewind(n.scope);
            },
          },
        ],
      })),
    [nudges, api, load, hide, openRewind],
  );

  useInboxItems("rewind", items);
}
