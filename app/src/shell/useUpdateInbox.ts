import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useApi } from "../api";
import type { UpdateView } from "../bindings/UpdateView";
import { wantSection } from "../screens/settings/target";
import { useInboxItems, useShell, type InboxItem } from "./context";
import { useOverlays } from "./overlayContext";
import { t } from "../i18n/t";
import { useShownPoll } from "./useShownPoll";
import { useToast } from "../components/toast-context";
import { useRetryUpdate } from "./updateRetry";

const POLL_MS = 10 * 60_000;

/**
 * v22 frame 09: "Moth 0.4 is ready" is one Needs-you item with Download and Later. Later comes back with the next daily
 * check, at most once a day (the backend remembers it). After a failed Windows install the item says so, its Update
 * installs again and Later drops it. An installer that stops while Moth is open shows a toast with Update. Also returns
 * the sync-compatibility strip, which has no dismiss.
 */
export function useUpdateInbox(): UpdateView["sync_strip"] {
  const api = useApi();
  const { go, revision, inbox: inboxPop } = useShell();
  const { openCount } = useOverlays();
  const toast = useToast();
  const retry = useRetryUpdate();
  const [view, setView] = useState<UpdateView | null>(null);

  const look = useCallback((alive: () => boolean) => void api.getUpdateView().then((v) => alive() && setView(v), () => undefined), [api]);
  useShownPoll(look, POLL_MS);
  const lastRevision = useRef(revision);
  useEffect(() => {
    if (lastRevision.current === revision) return;
    lastRevision.current = revision;
    let live = true;
    look(() => live);
    return () => {
      live = false;
    };
  }, [look, revision]);
  useEffect(
    () =>
      api.onUpdateFailed((message) => {
        toast(message, { action: { label: t("Update"), run: retry } });
        look(() => true);
      }),
    [api, toast, retry, look],
  );

  const later = useCallback(() => {
    setView((v) => (v ? { ...v, inbox: null } : v));
    void api.deferUpdate().catch(() => undefined);
  }, [api]);

  const inbox = view?.inbox ?? null;
  const countDue = Boolean(view && !view.count_note_seen && view.count_me);
  const items = useMemo<InboxItem[]>(() => {
    const out: InboxItem[] = [];
    if (inbox) {
      out.push({
        id: "update-ready",
        kind: t("Update"),
        icon: "arrows-clockwise",
        title: inbox.title,
        sub: inbox.sub,
        actions: [
          { id: "download", label: inbox.download, icon: inbox.retry ? "arrows-clockwise" : "download-simple", primary: true, run: inbox.retry ? retry : () => (wantSection("about"), go("settings", { tab: "about" })) },
          { id: "later", label: inbox.later, icon: "clock", run: later },
        ],
      });
    }
    if (countDue) {
      out.push({
        id: "user-count",
        kind: t("Needs your answer"),
        icon: "users-three",
        title: t("Moth's user count"),
        sub: t("Moth now counts its users."),
        actions: [{ id: "choose", label: t("Choose"), icon: "users-three", primary: true, run: () => { inboxPop?.hide(); openCount(); } }],
      });
    }
    return out;
  }, [inbox, countDue, go, later, retry, inboxPop, openCount]);
  useInboxItems("update", items);
  return view?.sync_strip ?? null;
}
