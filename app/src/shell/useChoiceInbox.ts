import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useApi } from "../api";
import type { ChoiceQuestions } from "../bindings/ChoiceQuestions";
import { useInboxItems, useShell, type InboxItem } from "./context";
import { useInboxLoadFailure } from "./useInboxLoadFailure";
import { t } from "../i18n/t";

/**
 * One Needs-you item per question Moth asks instead of picking a side when data conflicts: one button per answer.
 * An answer opens the "use it next time too?" step, or answers straight away when the question offers no way to
 * remember it. Reloads after any change, on a new day, and whenever the inbox is opened.
 */
export function useChoiceInbox() {
  const api = useApi();
  const { revision, openDialog, inbox } = useShell();
  const { hide, open } = inbox;
  const [view, setView] = useState<ChoiceQuestions | null>(null);
  const { setFailed, tries } = useInboxLoadFailure("choices", t("Moth couldn't load questions."));

  const seq = useRef({ n: 0 });
  const load = useCallback(() => {
    const mine = ++seq.current.n;
    api.getChoiceQuestions().then(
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
      (view?.items ?? []).map((q) => ({
        id: `choice:${q.id}`,
        kind: t("Needs your answer"),
        icon: "question",
        title: q.title,
        sub: q.sub,
        labelled: true,
        actions: q.options.map((o) => ({
          id: `answer:${o.id}`,
          label: o.label,
          run: () => {
            hide();
            openDialog({ kind: "remember", id: q.id, option: o.id });
          },
        })),
      })),
    [view, hide, openDialog],
  );

  useInboxItems("choices", items);
}
