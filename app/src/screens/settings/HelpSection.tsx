import type { HelpSection as HelpView } from "../../bindings/HelpSection";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { CheckDevice } from "./CheckDevice";
import { ProblemsList } from "./ProblemsList";
import { Section } from "./Section";
import { useApi } from "../../api";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { DISCORD_URL } from "../../shell/feedbackLinks";
import { messageOf } from "../../shell/useUndoable";
import { useFeedback } from "./useFeedback";

export function Help({ section }: { section: HelpView }) {
  const feedback = useFeedback();
  const shell = useShell();
  const api = useApi();
  const toast = useToast();
  const press = (id: string) => {
    if (id === "shortcuts") shell.openDialog({ kind: "shortcuts" });
    else if (id === "discord") void api.openLink(DISCORD_URL).catch((e: unknown) => toast(messageOf(e)));
    else feedback(id);
  };
  const noticed = section.rows.find((r) => r.id === "noticed");
  return (
    <Section head={section.head}>
      {section.rows.filter((r) => r.id !== "noticed").map((r) => (
        <div key={r.id} className="st-row" data-row={r.id}>
          <span className="st-row-text">
            <span className="st-row-label">{r.label}</span>
            <span className="st-row-sub">{r.sub}</span>
          </span>
          <Button size="sm" variant="secondary" icon={r.icon} onClick={() => press(r.id)}>
            {r.cta}
          </Button>
        </div>
      ))}
      {section.keychain_note && (
        <p className="st-note" data-row="keychain">
          {section.keychain_note}
        </p>
      )}
      <CheckDevice />
      {noticed && (
        <details className="st-fold" id="st-problems" data-row="noticed">
          <summary>
            <Icon name={noticed.icon} size={18} />
            <span className="st-row-text">
              <span className="st-row-label">{noticed.label}</span>
              <span className="st-row-sub">{noticed.sub}</span>
            </span>
          </summary>
          <ProblemsList />
        </details>
      )}
    </Section>
  );
}
