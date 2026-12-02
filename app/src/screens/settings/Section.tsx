import type { ReactNode } from "react";
import type { SectionHead } from "../../bindings/SectionHead";

export function Section({ head, children }: { head: Pick<SectionHead, "id" | "title"> & { description?: string }; children: ReactNode }) {
  return (
    <section id={`st-${head.id}`} className="st-section" aria-labelledby={head.title ? `st-h-${head.id}` : undefined}>
      {(head.title || head.description) && (
        <div className="st-section-head">
          <h2 id={`st-h-${head.id}`}>{head.title}</h2>
          {head.description && <p>{head.description}</p>}
        </div>
      )}
      <div className="st-section-body">{children}</div>
    </section>
  );
}
