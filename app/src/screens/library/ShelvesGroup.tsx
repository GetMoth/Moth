import { useState, type FormEvent } from "react";
import type { ChoiceFacet } from "../../bindings/ChoiceFacet";
import type { LibraryTexts } from "../../bindings/LibraryTexts";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { PlainInput } from "../../components/Input";
import { CheckRow, FilterSection } from "./FilterRow";
import { t } from "../../i18n/t";

export type ShelvesProps = {
  shelves: ReadonlyArray<ChoiceFacet>;
  texts: LibraryTexts;
  active: ReadonlyArray<string>;
  onToggle: (name: string) => void;
  onCreate: (name: string) => Promise<boolean>;
  onDelete: (name: string) => void;
  open: boolean;
  onFold: () => void;
};

export function ShelvesGroup({ shelves, texts, active, onToggle, onCreate, onDelete, open, onFold }: ShelvesProps) {
  const [draft, setDraft] = useState("");
  const name = draft.trim();
  const taken = shelves.some((s) => s.value === name);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!name || taken) return;
    void onCreate(name).then((created) => created && setDraft((d) => (d.trim() === name ? "" : d)));
  };
  return (
    <FilterSection title={t("Your shelves")} columns={1} ticked={active.length} open={open} onFold={onFold}>
      {shelves.map((s) => (
        <div key={s.value} className="lb-shelf">
          <CheckRow label={s.label} count={s.count} checked={active.includes(s.value)} onToggle={() => onToggle(s.value)} lead={<Icon name="bookmark-simple" className="lb-shelf-icon" />} />
          <Button variant="ghost" iconOnly icon="trash" aria-label={t("Delete shelf {}", s.label)} title={t("Delete shelf")} className="lb-shelf-del" onClick={() => onDelete(s.value)} />
        </div>
      ))}
      <form className="lb-shelf-form" onSubmit={submit}>
        <PlainInput className="input" aria-label={t("New shelf name")} placeholder={texts.new_shelf_placeholder} value={draft} onChange={(e) => setDraft(e.target.value)} />
        <Button type="submit" icon="plus" disabled={!name || taken}>
          {t("Add")}
        </Button>
      </form>
      <span className="lb-hint">{texts.shelf_hint}</span>
    </FilterSection>
  );
}
