import type { AboutSection as AboutView } from "../../bindings/AboutSection";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { useEffect, useState, type ReactNode } from "react";
import { DetailRow, LinkRow } from "./detail";
import { StarCard } from "../tonight/StarLine";
import { Section } from "./Section";
import { UpdateRows } from "./UpdateRows";
import { DataSources } from "./DataSources";
import { useApi } from "../../api";
import { t } from "../../i18n/t";

/** Rust writes commands in backticks; show them as code. */
function withCode(text: string) {
  return text.split("`").map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part));
}

/** Help & about: the version and updates, then one row to the licences, data sources, build and update command. */
export function About({ section, children }: { section: AboutView; children?: ReactNode }) {
  return (
    <Section head={section.head}>
      <UpdateRows about={section} />
      <StarRow />
      <DetailRow id="about-more" label={t("Licences and data sources")} />
      {children}
    </Section>
  );
}

/** "Star Moth on GitHub" for anyone who passed the Plan line by; only once a GitHub App is set up. */
function StarRow() {
  const api = useApi();
  const [available, setAvailable] = useState(false);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    let live = true;
    void api.getStarNudge().then((n) => live && setAvailable(n.available), () => undefined);
    return () => {
      live = false;
    };
  }, [api]);
  if (!available) return null;
  return open ? <StarCard start="now" onGone={() => setOpen(false)} /> : <LinkRow label={t("Star Moth on GitHub")} value="github.com/GetMoth/Moth" onOpen={() => setOpen(true)} />;
}

/** The detail page behind "Licences and data sources". */
export function AboutMore({ section }: { section: AboutView }) {
  const toast = useToast();
  const api = useApi();
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(section.command);
      toast(section.copied);
    } catch {
      return;
    }
  };
  return (
    <div className="st-about-more">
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
      <DataSources />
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
    </div>
  );
}
