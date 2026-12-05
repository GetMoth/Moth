import { useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { PlacementView } from "../bindings/PlacementView";
import { useInboxItems, useShell, type InboxItem } from "./context";
import { useToast } from "../components/toast-context";
import { useInboxLoadFailure } from "./useInboxLoadFailure";
import { useSingleFlight } from "./useSingleFlight";
import { useUndoable } from "./useUndoable";
import { t } from "../i18n/t";

/** One Needs-you item per sync: its games' unplaced store hours. */
export function usePlacementInbox() {
  const api = useApi();
  const undoable = useUndoable();
  const { once } = useSingleFlight();
  const { revision, openDialog, inbox, bumpRevision } = useShell();
  const toast = useToast();
  const hide = inbox.hide;
  const [view, setView] = useState<PlacementView | null>(null);

  const { setFailed, tries } = useInboxLoadFailure("placements", t("Moth couldn't load missed play."));

  useEffect(() => {
    let live = true;
    api.getPendingPlacements().then(
      (v) => live && (setView(v), setFailed(false)),
      () => live && (setView(null), setFailed(true)),
    );
    return () => {
      live = false;
    };
  }, [api, revision, tries, setFailed]);

  const items = useMemo<InboxItem[]>(
    () => [
      ...(view?.notes ?? []).map<InboxItem>((text, i) => ({
        id: `placement-note:${i}`,
        kind: t("Missed play"),
        icon: "info",
        title: text,
        info: true,
        actions: [],
      })),
      ...(view?.groups ?? []).map<InboxItem>((g) => ({
        id: `placement:${g.key}`,
        kind: t("Missed play"),
        icon: "clock-counter-clockwise",
        title: g.title,
        actions: [
          {
            id: "suggested",
            label: t("Use the suggested days"),
            icon: "magic-wand",
            run: () => void once(() => undoable(() => api.placeAllSuggested(g.key), (d) => d.summary, (message) => (toast(message), bumpRevision()))),
          },
          {
            id: "place",
            label: t("Choose the days"),
            icon: "calendar-check",
            primary: true,
            run: () => {
              hide();
              openDialog({ kind: "place", group: g.key });
            },
          },
        ],
      })),
    ],
    [view, api, undoable, once, hide, openDialog, toast, bumpRevision],
  );

  useInboxItems("placement", items);
}
