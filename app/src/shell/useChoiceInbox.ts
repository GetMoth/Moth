import { useEffect, useMemo, useState } from "react";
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
  const [day, setDay] = useState(0);

  useEffect(() => api.onDayChanged(() => setDay((d) => d + 1)), [api]);

  const { setFailed, tries } = useInboxLoadFailure("choices", t("Moth couldn't check for questions."));

  useEffect(() => {
    let live = true;
    api.getChoiceQuestions().then(
      (v) => live && (setView(v), setFailed(false)),
      () => live && (setView(null), setFailed(true)),
    );
    return () => {
      live = false;
    };
  }, [api, revision, day, open, tries, setFailed]);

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
