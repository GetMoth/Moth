import { useCallback, useDeferredValue, useEffect, useMemo, useState } from "react";
import { promptsFor } from "../../pad/prompts";
import { usePrompts } from "../../pad/usePrompts";
import { useCommands, useShell } from "../../shell/context";
import { wantSection } from "../settings/target";
import { useDisplay } from "../../shell/display";
import { useLayout } from "../../shell/layoutContext";
import "../../styles/library.css";
import { Band } from "./Band";
import { activeChips, onlyStatus, visibleTiles, withoutChip } from "./filtering";
import { libraryCommands } from "./commands";
import { LibraryFallback } from "./LibraryFallback";
import { LibraryBulkBar } from "./LibraryBulkBar";
import { LibraryHeader } from "./LibraryHeader";
import { LibraryBody } from "./LibraryBody";
import { TvLibrary } from "./TvLibrary";
import { ActiveChips, Toolbar } from "./Toolbar";
import { useLibraryActions } from "./useLibraryActions";
import { useLibraryData } from "./useLibraryData";
import { useLibraryState } from "./useLibraryState";
import { PhoneFound } from "./PhoneFound";
import { SavedViews } from "./SavedViews";
import { useSavedViews } from "./useSavedViews";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useSelection } from "./useSelection";
import { t, tp } from "../../i18n/t";

function DesktopLibrary() {
  const { view, error, mutate, retry } = useLibraryData();
  const shell = useShell();
  const connect = () => {
    wantSection("stores");
    shell.go("settings");
  };
  const layout = useLayout();
  const [wanted] = useState(() => shell.requestedTab("library"));
  const { clearTab } = shell;
  useEffect(() => clearTab(), [clearTab]);
  const state = useLibraryState(view, wanted);
  const { filters, prefs } = state;
  const deferredQuery = useDeferredValue(filters.query);
  const shownFilters = useMemo(() => (deferredQuery === filters.query ? filters : { ...filters, query: deferredQuery }), [filters, deferredQuery]);
  const tiles = useMemo(() => (view ? visibleTiles(view.tiles, shownFilters, state.sort) : []), [view, shownFilters, state.sort]);
  const sel = useSelection(tiles);
  const actions = useLibraryActions(mutate, sel.clear);
  const { clear: clearSelection } = sel;
  const selecting = sel.selected.size > 0;
  useEffect(() => {
    if (!selecting) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || document.querySelector('[role="dialog"]')) return;
      clearSelection();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selecting, clearSelection]);
  const saved = useSavedViews();
  const [sheetOpen, setSheetOpen] = useState(false);
  const filtersOpen = layout.mobile ? sheetOpen : prefs.filtersOpen;
  const setFiltersOpen = useCallback((open: boolean) => (layout.mobile ? setSheetOpen(open) : state.patchPrefs({ filtersOpen: open })), [layout.mobile, state]);
  const toggleFilters = useCallback(() => setFiltersOpen(!filtersOpen), [setFiltersOpen, filtersOpen]);
  const commands = useMemo(
    () => libraryCommands(() => document.getElementById("lb-search")?.focus(), toggleFilters, (view) => state.patchPrefs({ view })),
    [toggleFilters, state],
  );
  useCommands("library", commands);
  usePrompts("page", promptsFor("library"));

  if (!view) return <LibraryFallback message={error} onRetry={retry} />;
  const chips = activeChips(filters, view);
  const phone = layout.mobile;
  const n = tiles.length;
  const matchLabel = chips.length ? tp(n, "{} match", "{} matches") : "";
  const quick = view.phone.count > 0 && (
    <div className="lb-quick" role="group" aria-label={t("Quick filters")}>
      <button type="button" className="lb-quick-chip" aria-pressed={onlyStatus(filters) === "phone"} onClick={() => state.change({ statuses: onlyStatus(filters) === "phone" ? [] : ["phone"] })}>
        <Icon name="device-mobile" size={14} />
        {phone ? view.phone.label : view.phone_elsewhere} · {view.phone.count_label}
      </button>
    </div>
  );
  return (
    <div className="lb" data-screen-label="Library" data-desk={layout.desk}>
      <LibraryHeader title={view.title} sub={view.sub} onAdd={() => shell.openDialog({ kind: "add" })} extra={quick} />
      <Band band={view.band} installed={view.installed} onPick={(status) => state.change({ statuses: [status] })} />
      <section className="lb-games pn" aria-label={t("Games")}>
        <div className="pn-head">
          <h2 className="pn-title">{t("Games")}</h2>
        </div>
        <Toolbar view={view} query={filters.query} onQuery={(query) => state.change({ query })} sort={state.sort} onSort={(sort) => state.patchPrefs({ sort })} mode={prefs.view} onMode={(v) => state.patchPrefs({ view: v })} filtersOpen={filtersOpen} onToggleFilters={toggleFilters} chips={chips} matchLabel={matchLabel} />
        <SavedViews
          library={view}
          saved={saved}
          now={{ filters, sort: state.sort, mode: prefs.view }}
          phone={phone}
          onApply={(v) => {
            saved.setActive(v?.id ?? null);
            if (!v) {
              state.clear();
              return;
            }
            state.change({ ...v.filters });
            state.patchPrefs({ sort: v.sort, view: v.mode });
          }}
        />
        {phone && <PhoneFound />}
        <ActiveChips
          chips={chips}
          onRemove={(chip) => state.change(withoutChip(filters, chip))}
          onClear={state.clear}
          extra={
            onlyStatus(filters) === "wish" && n > 0 ? (
              <Button variant="secondary" icon="calendar-blank" className="lb-chips-end" onClick={() => shell.openDialog({ kind: "coming" })}>
                {view.texts.coming_up}
              </Button>
            ) : null
          }
        />
        <LibraryBody view={view} state={state} chips={chips} tiles={tiles} sel={sel} mobile={layout.mobile} filtersOpen={filtersOpen} onFiltersOpen={setFiltersOpen} actions={actions} onOpen={shell.openGame} onAdd={() => shell.openDialog({ kind: "add" })} onConnect={connect} />
      </section>
      {sel.selected.size > 0 && <LibraryBulkBar count={sel.selected.size} shelves={view.filters.shelves} notGames={onlyStatus(filters) === "notgame"} onClear={sel.clear} onAction={(a) => void actions.bulk([...sel.selected], a)} />}
    </div>
  );
}

/** The desktop Library is the tile list below; a TV or Steam Deck gets shelves and the controller layer (`TvLibrary`). */
export function Library() {
  const { tv } = useDisplay();
  return tv ? <TvLibrary /> : <DesktopLibrary />;
}
