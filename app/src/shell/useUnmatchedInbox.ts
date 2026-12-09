import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useApi } from "../api";
import type { UnmatchedView } from "../bindings/UnmatchedView";
import { useInboxItems, useShell, type InboxItem } from "./context";
import { useToast } from "../components/toast-context";
import { useInboxLoadFailure } from "./useInboxLoadFailure";
import { useUndoable } from "./useUndoable";
import { t } from "../i18n/t";

/**
 * One Needs-you item per program Moth saw running but couldn't match to a game: each is its own question with its
 * own Add and Ignore, and Rust already limits the list to the few longest-running. Reloads after any change, on a
 * new day, and whenever the inbox is opened (the watcher finds programs while the app sits open).
 */
export function useUnmatchedInbox() {
  const api = useApi();
  const undoable = useUndoable();
  const { revision, openDialog, inbox, bumpRevision } = useShell();
  const toast = useToast();
  const { hide, open } = inbox;
  const [view, setView] = useState<UnmatchedView | null>(null);
  const { setFailed, tries } = useInboxLoadFailure("unmatched", t("Moth couldn't load games to match."));

  const seq = useRef({ n: 0 });
  const load = useCallback(() => {
    const mine = ++seq.current.n;
    api.getUnmatched().then(
      (v) => mine === seq.current.n && (setView(v), setFailed(false)),
      () => mine === seq.current.n && (setView(null), setFailed(true)),
    );
  }, [api, setFailed]);

  useEffect(() => {
    const current = seq.current;
    load();
    return () => void ++current.n;
  }, [load, revision, tries]);

  const wasOpen = useRef(open);
  useEffect(() => {
    const opened = open && !wasOpen.current;
    wasOpen.current = open;
    if (opened) load();
  }, [open, load]);

  const items = useMemo<InboxItem[]>(
    () =>
      (view?.items ?? []).map((u) => ({
        id: `unmatched:${u.id}`,
        kind: t("New program"),
        icon: "question",
        title: u.title,
        sub: u.sub,
        actions: [
          { id: "ignore", label: u.ignore_label, icon: "eye-slash", run: () => void undoable(() => api.ignoreUnmatched(u.id), undefined, (message) => (toast(message), bumpRevision())) },
          {
            id: "add",
            label: u.add_label,
            icon: "plus",
            primary: true,
            run: () => {
              hide();
              openDialog({ kind: "unmatched", id: u.id });
            },
          },
        ],
      })),
    [view, api, undoable, hide, openDialog, toast, bumpRevision],
  );

  useInboxItems("unmatched", items);
}
