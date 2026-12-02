export type ViewMode = "grid" | "list";
/** `collapsed`: the filter sections folded shut, by id. */
export type LibraryPrefs = { view: ViewMode; sort: string | null; filtersOpen: boolean; collapsed: string[] };

const KEY = "moth.library.prefs";
export const DEFAULT_PREFS: LibraryPrefs = { view: "grid", sort: null, filtersOpen: false, collapsed: ["sort", "shelves", "time", "stores", "platforms", "genres", "features"] };

export function loadPrefs(): LibraryPrefs {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return DEFAULT_PREFS;
    const p = JSON.parse(raw) as Partial<LibraryPrefs>;
    return {
      view: p.view === "list" ? "list" : "grid",
      sort: typeof p.sort === "string" ? p.sort : null,
      filtersOpen: p.filtersOpen === true,
      collapsed: Array.isArray(p.collapsed) ? p.collapsed.filter((c): c is string => typeof c === "string") : [],
    };
  } catch {
    return DEFAULT_PREFS;
  }
}

export function savePrefs(p: LibraryPrefs): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(p));
  } catch {
    /* storage unavailable: the choice just doesn't persist */
  }
}
