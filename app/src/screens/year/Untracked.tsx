import type { UntrackedRow } from "../../bindings/UntrackedRow";
import { Button } from "../../components/Button";
import { Art } from "./Art";
import { useOpenPlacement } from "./useOpenPlacement";
import { t } from "../../i18n/t";

export type UntrackedProps = { rows: UntrackedRow[]; onOpen: (appid: string) => void };

export function Untracked({ rows, onOpen }: UntrackedProps) {
  const choose = useOpenPlacement();
  if (!rows.length) return null;
  return (
    <section className="yr-untracked" aria-label={t("Untracked play")}>
      <h2>{t("Untracked play")}</h2>
      {rows.map((r) => (
        <div key={r.id} className="yr-untracked-row" data-status={r.status}>
          <Art appid={r.appid} name={r.name} onOpen={() => onOpen(r.appid)} />
          <div title={r.title}>
            <span>{r.name}</span>
            <span>{r.line}</span>
          </div>
          {r.action && (
            <Button variant="secondary" onClick={() => choose(r.group)}>
              {r.action}
            </Button>
          )}
        </div>
      ))}
    </section>
  );
}
