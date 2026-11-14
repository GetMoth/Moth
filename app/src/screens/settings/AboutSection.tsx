import type { AboutSection as AboutView } from "../../bindings/AboutSection";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { Section } from "./Section";
import { UpdateRows } from "./UpdateRows";
import { useApi } from "../../api";
import { t } from "../../i18n/t";

/** Rust writes commands in backticks; show them as code. */
function withCode(text: string) {
  return text.split("`").map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part));
}

export function About({ section }: { section: AboutView }) {
  const toast = useToast();
  const api = useApi();
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(section.command);
      toast(section.copied);
    } catch {
      // The webview may block the clipboard; the command is on screen as selectable text.
    }
  };
  return (
    <Section head={section.head}>
      <UpdateRows about={section} />
      <ul className="st-about-links" aria-label={t("Licences")}>
        {section.links.map((l) => (
          <li key={l.id}>
            <button type="button" className="st-link" data-link={l.id} onClick={() => void api.openLink(l.url).catch((e: unknown) => toast(messageOf(e)))}>
              {l.label}
              <Icon name="arrow-up-right" />
            </button>
          </li>
        ))}
      </ul>
      <dl className="st-about">
        {section.rows.filter((r) => r.id !== "version").map((r) => (
          <div key={r.id} data-row={r.id}>
            <dt>{r.label}</dt>
            <dd>{r.value}</dd>
          </div>
        ))}
      </dl>
      <p className="st-about-status" data-tone={section.status.tone} data-kind={section.status.kind}>
        {withCode(section.status.text)}
      </p>
      <details className="st-fold">
        <summary>
          <Icon name="terminal-window" size={18} />
          <span className="st-row-text">
            <span className="st-row-label">{section.command_label}</span>
          </span>
        </summary>
        <div className="st-row st-about-cmd">
          <span className="st-row-text">
            <code className="st-about-code">{section.command}</code>
          </span>
          <Button size="sm" icon="copy" onClick={() => void copy()}>
            {section.copy_cta}
          </Button>
        </div>
        <p className="st-note">
          {section.rollback_label}: <code>{section.rollback_command}</code>
        </p>
      </details>
    </Section>
  );
}
