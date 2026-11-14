import { useEffect, useState } from "react";
import { useApi } from "../api";
import type { ChoiceQuestion } from "../bindings/ChoiceQuestion";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { DialogError } from "../components/DialogError";
import { useToast } from "../components/toast-context";
import { useShell } from "../shell/context";
import { t } from "../i18n/t";
import { useSingleFlight } from "../shell/useSingleFlight";
import { messageOf } from "../shell/useUndoable";

/** The second step of a Needs-you choice: use this answer just this time, or keep it so Moth does it by itself next time. */
export function RememberChoiceDialog({ id, option, onClose }: { id: string; option: string; onClose: () => void }) {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision } = useShell();
  const [question, setQuestion] = useState<ChoiceQuestion | null>(null);

  useEffect(() => {
    let live = true;
    api.getChoiceQuestions().then(
      (v) => live && setQuestion(v.items.find((q) => q.id === id) ?? null),
      () => live && setQuestion(null),
    );
    return () => {
      live = false;
    };
  }, [api, id]);

  const { busy, once } = useSingleFlight();
  const [failed, setFailed] = useState<string | null>(null);
  const answer = (remember: string | null) =>
    once(async () => {
      setFailed(null);
      try {
        toast(await api.answerChoice(id, option, remember));
        bumpRevision();
        onClose();
      } catch (e) {
        setFailed(messageOf(e));
      }
    });

  const chosen = question?.options.find((o) => o.id === option)?.label ?? option;
  return (
    <Dialog
      title={t("Do the same next time?")}
      onClose={onClose}
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="primary" autoFocus disabled={busy || !question} onClick={() => void answer(null)}>{t("Only this time")}</Button>
        </>
      }
    >
      <div className="dg-stack">
        <span>{t("You chose:")} <strong>{chosen}</strong>. {t("Pick how often Moth should do this by itself, or only now and ask again next time.")}</span>
        {question?.offers.map((o) => (
          <Button key={o.scope} variant="secondary" disabled={busy} onClick={() => void answer(o.scope)}>{o.label}</Button>
        ))}
        <DialogError message={failed} />
        <span className="st-row-sub">{t("You can change or undo what Moth remembers in Settings, under Data.")}</span>
      </div>
    </Dialog>
  );
}
