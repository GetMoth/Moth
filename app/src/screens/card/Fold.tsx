import type { ReactNode } from "react";
import { Icon } from "../../components/Icon";

/** One line that opens to the detail under it: the label, a short summary, and a caret. */
export function Fold({ label, summary, open, children, className }: { label: string; summary?: ReactNode; open?: boolean; children: ReactNode; className?: string }) {
  return (
    <details className={className ? `cd-fold ${className}` : "cd-fold"} open={open}>
      <summary className="cd-fold-sum">
        <span className="cd-label">{label}</span>
        {summary && <span className="cd-fold-say">{summary}</span>}
        <Icon name="caret-down" className="cd-fold-caret" />
      </summary>
      <div className="cd-fold-body">{children}</div>
    </details>
  );
}
