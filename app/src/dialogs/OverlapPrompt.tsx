import { useEffect, useRef, useState } from "react";
import type { ChoiceQuestion } from "../bindings/ChoiceQuestion";
import { Button } from "../components/Button";
import { Select } from "../components/Input";
import { t } from "../i18n/t";

export type OverlapPromptProps = {
  question: ChoiceQuestion;
  busy: boolean;
  onChoose: (choice: string, remember: string | null) => void;
  onBack: () => void;
};

/** Inline overlap decision inside Log missed play / Fix hours so the person resolves it without bouncing to Notifications. */
export function OverlapPrompt({ question, busy, onChoose, onBack }: OverlapPromptProps) {
  const [remember, setRemember] = useState("");
  const boxRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const first = boxRef.current?.querySelector<HTMLElement>(".dg-overlap-acts button:not(:disabled)");
    first?.focus();
  }, [question.id]);
  const rememberOptions = [
    { value: "", label: t("Only this time") },
    ...question.offers.map((o) => ({ value: o.scope, label: o.label })),
  ];
  return (
    <div ref={boxRef} className="dg-overlap" role="region" aria-label={question.title}>
      <p className="dg-overlap-title">{question.title}</p>
      <p className="dg-note">{question.sub}</p>
      {question.offers.length > 0 && (
        <Select label={t("Do the same next time?")} value={remember} onChange={(e) => setRemember(e.target.value)} options={rememberOptions} />
      )}
      <div className="dg-overlap-acts">
        {question.options.map((o, i) => (
          <Button key={o.id} variant={i === 0 ? "primary" : i === 1 ? "secondary" : "ghost"} disabled={busy} onClick={() => onChoose(o.id, remember || null)}>
            {o.label}
          </Button>
        ))}
        <Button variant="ghost" disabled={busy} onClick={onBack}>
          {t("Back")}
        </Button>
      </div>
    </div>
  );
}
