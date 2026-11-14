import type { ReactNode } from "react";
import { Button } from "../../components/Button";
import { t } from "../../i18n/t";

export function LibraryHeader({ title, sub, onAdd, extra }: { title: string; sub: string; onAdd: () => void; extra?: ReactNode }) {
  return (
    <div className="lb-head">
      <div className="lb-head-title">
        <h1 className="t-page-h1">{t("Library")}</h1>
        <span className="lb-count">{title}</span>
        <p className="lb-sub">{sub}</p>
      </div>
      {extra}
      <Button variant="ghost" icon="plus" onClick={onAdd}>
        {t("Add game")}
      </Button>
    </div>
  );
}
