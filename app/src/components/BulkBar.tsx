import type { ReactNode } from "react";
import { Button } from "./Button";
import { t } from "../i18n/t";

export type BulkBarProps = {
  count: number;
  onClear: () => void;
  children: ReactNode;
};

export function BulkBar({ count, onClear, children }: BulkBarProps) {
  return (
    <div className="m-bulk" role="region" aria-label={t("Selection actions")}>
      <span className="m-bulk-count">{t("{} selected", count)}</span>
      {children}
      <Button variant="ghost" iconOnly size="sm" icon="x" aria-label={t("Clear selection")} onClick={onClear} />
    </div>
  );
}
