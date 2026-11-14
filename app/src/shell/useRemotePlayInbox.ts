import { useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { RemotePlayQuestion } from "../bindings/RemotePlayQuestion";
import { useInboxItems, useShell, type InboxItem } from "./context";
import { t } from "../i18n/t";

/** Remote Play streams that ended with no game picked (Phase 15a): each waits in Needs you until it is
 *  answered, and a stream that just ended opens the question it left at once (one saved to a game opens nothing). */
export function useRemotePlayInbox() {
  const api = useApi();
  const { revision, bumpRevision, openDialog, inbox } = useShell();
  const { hide, open } = inbox;
  const [questions, setQuestions] = useState<RemotePlayQuestion[]>([]);
  const [ended, setEnded] = useState(0);

  useEffect(
    () =>
      api.onRemotePlayEnded((questionId) => {
        bumpRevision();
        setEnded((n) => n + 1);
        if (questionId !== null) openDialog({ kind: "remoteplay", id: questionId });
      }),
    [api, bumpRevision, openDialog],
  );

  useEffect(() => {
    let live = true;
    api.getRemotePlayQuestions().then(
      (q) => live && setQuestions(q),
      () => live && setQuestions([]),
    );
    return () => {
      live = false;
    };
  }, [api, revision, open, ended]);

  const items = useMemo<InboxItem[]>(
    () =>
      questions.map((q) => ({
        id: `remoteplay:${q.id}`,
        kind: q.tag ? t("Remote Play · {}", q.tag) : t("Remote Play"),
        icon: "television-simple",
        title: q.title,
        sub: q.sub,
        actions: [
          {
            id: "answer",
            label: q.save_label,
            icon: "check",
            primary: true,
            run: () => {
              hide();
              openDialog({ kind: "remoteplay", id: q.id });
            },
          },
        ],
      })),
    [questions, hide, openDialog],
  );

  useInboxItems("remoteplay", items);
}
