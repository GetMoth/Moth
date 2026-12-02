import { useId, type ReactNode } from "react";
import { Icon } from "../../components/Icon";

export type CheckRowProps = { label: string; count?: number | string; checked: boolean; onToggle: () => void; lead?: ReactNode };

/** One tickable value: a real checkbox, so Space and screen readers work as they do anywhere. */
export function CheckRow({ label, count, checked, onToggle, lead }: CheckRowProps) {
  return (
    <label className="lb-check">
      <input type="checkbox" className="lb-box" checked={checked} onChange={onToggle} />
      {lead}
      <span className="lb-check-label">{label}</span>
      {count !== undefined && <span className="lb-check-count">{count}</span>}
    </label>
  );
}

export function RadioRow({ name, label, checked, onPick }: { name: string; label: string; checked: boolean; onPick: () => void }) {
  return (
    <label className="lb-check">
      <input type="radio" className="lb-radio" name={name} checked={checked} onChange={onPick} />
      <span className="lb-check-label">{label}</span>
    </label>
  );
}

export type FilterSectionProps = {
  title: string;
  open: boolean;
  onFold: () => void;
  /** Ticked in this section, shown beside the title so a folded section still says it filters. */
  ticked?: number;
  /** The current value, shown while the section is folded. */
  summary?: string;
  /** Two columns of short values, or one for rows with their own buttons. */
  columns?: 1 | 2;
  children: ReactNode;
};

export function FilterSection({ title, open, onFold, ticked = 0, summary, columns = 2, children }: FilterSectionProps) {
  const body = useId();
  return (
    <section className="lb-section" aria-label={title}>
      <button type="button" className="lb-section-head" aria-expanded={open} aria-controls={body} onClick={onFold}>
        <span>{title}</span>
        {ticked > 0 && <span className="lb-section-ticked">{ticked}</span>}
        {!open && summary && <span className="lb-section-summary">{summary}</span>}
        <Icon name="caret-up" className="lb-section-caret" />
      </button>
      {open && (
        <div id={body} className="lb-checks" data-columns={columns}>
          {children}
        </div>
      )}
    </section>
  );
}
