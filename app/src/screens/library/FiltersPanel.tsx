import type { ChoiceFacet } from "../../bindings/ChoiceFacet";
import type { LibraryView } from "../../bindings/LibraryView";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { CheckRow, FilterSection, RadioRow } from "./FilterRow";
import { toggled, type Filters, type ListKey } from "./filtering";
import { ShelvesGroup } from "./ShelvesGroup";
import { StatusDot, type DotKind } from "./StatusDot";
import { t } from "../../i18n/t";

export type FiltersPanelProps = {
  view: LibraryView;
  filters: Filters;
  anyActive: boolean;
  onChange: (patch: Partial<Filters>) => void;
  onClear: () => void;
  sort: string;
  onSort: (key: string) => void;
  collapsed: ReadonlyArray<string>;
  onFold: (id: string) => void;
  onCreateShelf: (name: string) => Promise<boolean>;
  onDeleteShelf: (name: string) => void;
};

/** The library's filters as one column of folding sections, like a store's: tick as many as you like. */
export function FiltersPanel(p: FiltersPanelProps) {
  const { view, filters: f, onChange } = p;
  const { statuses, shelves, time_for_you, stores, platforms, genres, features } = view.filters;
  const open = (id: string) => !p.collapsed.includes(id);
  const section = (id: string) => ({ open: open(id), onFold: () => p.onFold(id) });
  const choices = (key: Exclude<ListKey, "statuses" | "times">, facets: ReadonlyArray<ChoiceFacet>, logos = false) =>
    facets.map((c) => <CheckRow key={c.value} lead={logos ? c.value.toLowerCase() === "local" ? <Icon name="hard-drives" size={16} /> : <BrandLogo id={c.value} size={16} /> : undefined} label={c.label} count={c.count} checked={f[key].includes(c.value)} onToggle={() => onChange({ [key]: toggled(f[key], c.value) })} />);
  return (
    <aside className="lb-side" aria-label={t("Library filters")}>
      <div className="lb-side-head">
        <span className="lb-side-title">{t("Filters")}</span>
        {p.anyActive && (
          <Button variant="ghost" icon="x" onClick={p.onClear}>
            {t("Clear filters")}
          </Button>
        )}
      </div>
      <FilterSection title={t("Sort by")} columns={1} summary={view.sorts.find((s) => s.key === p.sort)?.label} {...section("sort")}>
        <div role="radiogroup" aria-label={t("Sort by")} className="lb-radios">
          {view.sorts.map((s) => (
            <RadioRow key={s.key} name="lb-sort" label={s.label} checked={p.sort === s.key} onPick={() => p.onSort(s.key)} />
          ))}
        </div>
      </FilterSection>
      <FilterSection title={t("Status")} ticked={f.statuses.length} {...section("status")}>
        {statuses
          .filter((s) => s.key !== "all")
          .map((s) => (
            <CheckRow key={s.key} lead={<StatusDot kind={s.key as DotKind} />} label={s.label} count={s.count_label} checked={f.statuses.includes(s.key)} onToggle={() => onChange({ statuses: toggled(f.statuses, s.key) })} />
          ))}
      </FilterSection>
      <ShelvesGroup shelves={shelves} texts={view.texts} active={f.shelves} onToggle={(n) => onChange({ shelves: toggled(f.shelves, n) })} onCreate={p.onCreateShelf} onDelete={p.onDeleteShelf} {...section("shelves")} />
      <FilterSection title={t("Time for you")} ticked={f.times.length} {...section("time")}>
        {time_for_you.flatMap((b) =>
          b.bucket === null ? [] : [<CheckRow key={b.bucket} label={b.label} count={b.count} checked={f.times.includes(b.bucket)} onToggle={() => onChange({ times: toggled(f.times, b.bucket as NonNullable<typeof b.bucket>) })} />],
        )}
      </FilterSection>
      <FilterSection title={t("Store")} ticked={f.stores.length} {...section("stores")}>
        {choices("stores", stores, true)}
      </FilterSection>
      {platforms.length > 0 && (
        <FilterSection title={t("Platform")} ticked={f.platforms.length} {...section("platforms")}>
          {choices("platforms", platforms)}
        </FilterSection>
      )}
      <FilterSection title={t("Genre")} ticked={f.genres.length} {...section("genres")}>
        {choices("genres", genres)}
      </FilterSection>
      {features.length > 0 && (
        <FilterSection title={t("Features")} ticked={f.features.length} {...section("features")}>
          {choices("features", features)}
        </FilterSection>
      )}
    </aside>
  );
}
