import type { ReactNode } from "react";
import type { LibraryView } from "../../bindings/LibraryView";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Select } from "../../components/Input";
import { SegmentedControl } from "../../components/SegmentedControl";
import type { Chip } from "./filtering";
import type { ViewMode } from "./prefs";
import { t } from "../../i18n/t";

const viewOptions = () =>
  [
    { value: "grid", label: t("Covers"), icon: "squares-four" },
    { value: "list", label: t("List"), icon: "rows" },
  ] as const;

export type ToolbarProps = {
  view: LibraryView;
  query: string;
  onQuery: (q: string) => void;
  sort: string;
  onSort: (s: string) => void;
  mode: ViewMode;
  onMode: (m: ViewMode) => void;
  filtersOpen: boolean;
  onToggleFilters: () => void;
  chips: ReadonlyArray<Chip>;
  matchLabel: string;
};

export function Toolbar(p: ToolbarProps) {
  return (
    <div className="lb-toolbar">
      <label className="lb-search" data-field="search">
        <Icon name="magnifying-glass" />
        <input id="lb-search" className="input" type="search" aria-label={t("Find a game")} placeholder={p.view.texts.search_placeholder} value={p.query} onChange={(e) => p.onQuery(e.target.value)} />
      </label>
      <Select className="lb-sort" aria-label={t("Sort")} value={p.sort} onChange={(e) => p.onSort(e.target.value)} options={p.view.sorts.map((s) => ({ value: s.key, label: s.label }))} />
      <SegmentedControl label={t("View")} value={p.mode} onChange={p.onMode} options={viewOptions()} />
      <Button icon="faders" aria-expanded={p.filtersOpen} onClick={p.onToggleFilters}>
        {(p.filtersOpen ? t("Hide filters") : t("Filters")) + (p.chips.length > 0 ? ` · ${p.chips.length}` : "")}
      </Button>
      <span className="lb-spacer" />
      <span className="lb-match" role="status">
        {p.matchLabel}
      </span>
    </div>
  );
}

export function ActiveChips({ chips, onRemove, onClear, extra }: { chips: ReadonlyArray<Chip>; onRemove: (chip: Chip) => void; onClear: () => void; extra?: ReactNode }) {
  if (chips.length === 0) return null;
  return (
    <div className="lb-chips">
      {chips.map((c) => (
        <button key={`${c.key}:${c.value}`} type="button" className="lb-chip" aria-label={t("Remove filter {}", c.label)} onClick={() => onRemove(c)}>
          {c.label}
          <Icon name="x" />
        </button>
      ))}
      <Button variant="ghost" onClick={onClear}>
        {t("Clear all")}
      </Button>
      {extra}
    </div>
  );
}
