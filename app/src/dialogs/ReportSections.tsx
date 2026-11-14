import { useState } from "react";
import type { PreviewSection } from "../bindings/PreviewSection";
import { Icon } from "../components/Icon";

/** The report as four collapsible sections in Geist Mono: what the person reads is what is sent. */
export function ReportSections({ sections }: { sections: ReadonlyArray<PreviewSection> }) {
  return (
    <div className="rp-sections" data-testid="report-sections">
      {sections.map((s) => (
        <Section key={s.id} section={s} />
      ))}
    </div>
  );
}

function Section({ section }: { section: PreviewSection }) {
  const [open, setOpen] = useState(section.open);
  return (
    <div className="rp-section" data-section={section.id} data-open={open ? "1" : undefined}>
      <button type="button" className="rp-section-head" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon name={open ? "caret-down" : "caret-right"} size={14} />
        <span className="rp-section-text">
          <span className="rp-section-title">{section.title}</span>
          <span className="rp-section-hint">{section.hint}</span>
        </span>
        <span className="rp-section-count">{section.count}</span>
      </button>
      {open && (
        <pre className="rp-lines" data-testid={`report-${section.id}`}>
          {section.lines.join("\n")}
        </pre>
      )}
    </div>
  );
}
