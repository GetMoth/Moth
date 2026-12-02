import { useCallback, useEffect, useMemo, useState } from "react";
import type { LibraryView } from "../../bindings/LibraryView";
import type { SortRanks } from "../../bindings/SortRanks";
import { NO_FILTERS, toggled, type Filters } from "./filtering";
import { loadPrefs, savePrefs, type LibraryPrefs } from "./prefs";

export function useLibraryState(view: LibraryView | null, initialStatus: string | null = null) {
  const [picked, setFilters] = useState<Filters>(() => (initialStatus ? { ...NO_FILTERS, statuses: [initialStatus] } : NO_FILTERS));
  const [prefs, setPrefs] = useState<LibraryPrefs>(loadPrefs);
  useEffect(() => savePrefs(prefs), [prefs]);

  const change = useCallback((patch: Partial<Filters>) => setFilters((f) => ({ ...f, ...patch })), []);
  const clear = useCallback(() => setFilters(NO_FILTERS), []);
  const patchPrefs = useCallback((patch: Partial<LibraryPrefs>) => setPrefs((p) => ({ ...p, ...patch })), []);
  const fold = useCallback((id: string) => setPrefs((p) => ({ ...p, collapsed: toggled(p.collapsed, id) })), []);

  const filters = useMemo(() => {
    if (!view) return picked;
    const known = new Set(view.filters.shelves.map((s) => s.value));
    return picked.shelves.every((id) => known.has(id)) ? picked : { ...picked, shelves: picked.shelves.filter((id) => known.has(id)) };
  }, [picked, view]);

  const known = view?.sorts.some((s) => s.key === prefs.sort);
  const sort = (known ? prefs.sort : view?.sorts[0]?.key ?? "suggested") as keyof SortRanks;
  return { filters, change, clear, prefs, patchPrefs, fold, sort };
}
