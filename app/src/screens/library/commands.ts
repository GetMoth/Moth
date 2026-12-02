import type { Command } from "../../shell/context";
import { t } from "../../i18n/t";

export function libraryCommands(focusSearch: () => void, toggleFilters: () => void, setMode: (m: "grid" | "list") => void): Command[] {
  return [
    { id: "library-search", label: t("Search library"), icon: "magnifying-glass", run: focusSearch },
    { id: "library-filters", label: t("Show or hide library filters"), icon: "faders", run: toggleFilters },
    { id: "library-covers", label: t("Library: show covers"), icon: "squares-four", run: () => setMode("grid") },
    { id: "library-list", label: t("Library: show list"), icon: "rows", run: () => setMode("list") },
  ];
}

/** The Library's Menu list on a TV, where the cover and list views and a focused search box mean nothing. */
export function tvLibraryCommands(search: () => void, filters: () => void, select: () => void): Command[] {
  return [
    { id: "library-search", label: t("Search library"), icon: "magnifying-glass", run: search },
    { id: "library-filters", label: t("Filters and sort"), icon: "faders", run: filters },
    { id: "library-select", label: t("Select games"), icon: "check-square", run: select },
  ];
}
