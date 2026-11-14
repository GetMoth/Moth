import type { ReactNode } from "react";
import { pct } from "./partsUtil";
import { themed } from "../../components/themed";

export function SectionHead({ title, lead }: { title: string; lead: string }) {
  return (
    <div className="yr-head">
      <h2>{title}</h2>
      <p className="yr-lead">{lead}</p>
    </div>
  );
}

export function Swatch({ color }: { color: string }) {
  return <span className="yr-swatch" aria-hidden="true" style={{ background: themed(color) }} />;
}

export function Empty({ children }: { children: ReactNode }) {
  return (
    <p className="yr-empty" role="status">
      {children}
    </p>
  );
}

/** A tab whose every section is missing shows one honest line instead of blank space. */
export function TabBody({ empty, sections, children }: { empty: string; sections: unknown[]; children: ReactNode }) {
  if (sections.every((s) => !s)) return <Empty>{empty}</Empty>;
  return <div className="yr-tab">{children}</div>;
}

export function Legend({ items }: { items: { key: string; label: string; color: string; count?: number }[] }) {
  return (
    <div className="yr-legend">
      {items.map((i) => (
        <span key={i.key}>
          <Swatch color={i.color} />
          {i.label}
          {i.count !== undefined && <span className="yr-mono">{i.count}</span>}
        </span>
      ))}
    </div>
  );
}

export function Ticks({ ticks }: { ticks: { label: string; x: number }[] }) {
  return (
    <div className="yr-ticks" aria-hidden="true">
      {ticks.map((t) => (
        <span key={`${t.label}@${t.x}`} style={{ insetInlineStart: pct(t.x) }}>
          {t.label}
        </span>
      ))}
    </div>
  );
}
