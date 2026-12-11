import type { CSSProperties, ReactNode } from "react";
import { Icon } from "../../components/Icon";
import { useOpenDetail } from "./detailContext";

type RowProps = { id: string; label: string; tag?: ReactNode; value?: ReactNode; lead?: ReactNode; sub?: string; tone?: "danger" | "action"; testId?: string; brand?: string };

/** One short row: label (with an optional tag beside it), an optional value on the right, and an arrow. Pressing it opens the detail page `id`. */
export function DetailRow({ id, label, tag, value, lead, sub, tone, testId, brand }: RowProps) {
  const open = useOpenDetail();
  return (
    <button type="button" className="st-row st-drow" data-detail={id} data-tone={tone} data-testid={testId} data-connected={brand ? "true" : undefined} style={brand ? ({ "--brand": brand } as CSSProperties) : undefined} onClick={() => open({ id, title: label })}>
      {lead}
      <span className="st-row-text">
        {tag ? (
          <span className="st-row-head">
            <span className="st-row-label">{label}</span>
            {tag}
          </span>
        ) : (
          <span className="st-row-label">{label}</span>
        )}
        {sub && <span className="st-row-sub">{sub}</span>}
      </span>
      {value !== undefined && value !== null && value !== "" && <span className="st-drow-value">{value}</span>}
      <Icon name="caret-right" size={16} />
    </button>
  );
}

/** A row that leaves the app for a web page (the guides). */
export function LinkRow({ label, value, onOpen }: { label: string; value?: string; onOpen: () => void }) {
  return (
    <button type="button" className="st-row st-drow" onClick={onOpen}>
      <span className="st-row-text">
        <span className="st-row-label">{label}</span>
      </span>
      {value && <span className="st-drow-value">{value}</span>}
      <Icon name="arrow-up-right" size={16} />
    </button>
  );
}

/** A plain section: an optional small label over a rounded box of rows. */
export function Rows({ id, title, children }: { id: string; title?: string; children: ReactNode }) {
  return (
    <section id={`st-${id}`} className="st-section" aria-label={title || undefined}>
      {title && (
        <div className="st-section-head">
          <h2>{title}</h2>
        </div>
      )}
      <div className="st-section-body">{children}</div>
    </section>
  );
}
