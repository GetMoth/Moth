import { TvStoreMarks } from "../../tv/logos";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ShelfView } from "../../bindings/ShelfView";
import type { SortRanks } from "../../bindings/SortRanks";
import { Button } from "../../components/Button";
import { focusedStop } from "../../pad/focusedStop";
import { promptsFor } from "../../pad/prompts";
import { usePadAction } from "../../pad/usePadAction";
import { usePrompts } from "../../pad/usePrompts";
import { useCommands, useShell } from "../../shell/context";
import { rememberedFocus, useFocusMemory } from "../../shell/focusMemory";
import "../../styles/library.css";
import "../../styles/tv-library.css";
import { tvLibraryCommands } from "./commands";
import { activeChips, onlyStatus, visibleTiles, withoutChip } from "./filtering";
import { LibraryFallback } from "./LibraryFallback";
import { LibraryBulkBar } from "./LibraryBulkBar";
import { Shelves } from "./Shelves";
import { ActiveChips } from "./Toolbar";
import { TvFilters } from "./TvFilters";
import { TvGrid } from "./TvGrid";
import { TvSearch } from "./TvSearch";
import { useLibraryActions } from "./useLibraryActions";
import { useLibraryData } from "./useLibraryData";
import { useLibraryState } from "./useLibraryState";
import { useSelection } from "./useSelection";
import { useShelfPad } from "./useShelfPad";
import { useShelvesData } from "./useShelvesData";
import { TvBand } from "./TvBand";
import { TvSavedViews } from "./TvSavedViews";
import { useSavedViews } from "./useSavedViews";
import { t, tp } from "../../i18n/t";

const TV_SORT = "a_to_z";

/** The Library on a TV or Steam Deck (Phase 13d, frames 1e to 1k): shelves, then All games; Y opens search or filters; hold X selects. */
export function TvLibrary() {
  const { view, error, mutate, retry } = useLibraryData();
  const shell = useShell();
  const [wanted] = useState(() => shell.requestedTab("library"));
  const { clearTab } = shell;
  useEffect(() => clearTab(), [clearTab]);
  const state = useLibraryState(view, wanted);
  const { filters } = state;
  const [sort, setSort] = useState<string>(TV_SORT);
  const [showAll, setShowAll] = useState(wanted !== null);
  const [searching, setSearching] = useState(false);
  const [panel, setPanel] = useState(false);
  const [inGrid, setInGrid] = useState(false);
  const saved = useSavedViews();
  const { shelves, failed } = useShelvesData(view !== null);
  const tiles = useMemo(() => (view ? visibleTiles(view.tiles, filters, sort as keyof SortRanks) : []), [view, filters, sort]);
  const sel = useSelection(tiles);
  const actions = useLibraryActions(mutate, sel.clear);
  const memory = useFocusMemory("library");
  const rootRef = useRef<HTMLDivElement | null>(null);
  const ref = useCallback(
    (el: HTMLDivElement | null) => {
      rootRef.current = el;
      memory(el);
    },
    [memory],
  );

  const chips = view ? activeChips(filters, view) : [];
  const selecting = sel.selected.size > 0;
  const mode = searching ? "search" : showAll || chips.length > 0 ? "grid" : "shelves";
  const queued = useMemo(() => new Set(view?.tiles.filter((tile) => tile.up_next !== null).map((tile) => tile.appid)), [view]);
  const ready = view !== null && (shelves !== null || failed);

  const bulkBar = () => document.querySelector<HTMLElement>(".m-bulk button");
  const lastCover = () => {
    const key = rememberedFocus("library");
    return Array.from(document.querySelectorAll<HTMLElement>("[data-focus-key]")).find((e) => e.getAttribute("data-focus-key") === key) ?? document.querySelector<HTMLElement>("[data-pad-start]");
  };
  const onEnd = useCallback(() => {
    if (sel.selected.size > 0) bulkBar()?.focus();
    return true;
  }, [sel.selected]);
  useShelfPad(rootRef, ready && mode !== "search", onEnd);

  const activate = useCallback((appid: string) => (sel.selected.size > 0 ? sel.toggle(appid) : shell.openGame(appid)), [sel, shell]);
  const openSearch = useCallback(() => setSearching(true), []);
  const leaveBrowse = useCallback(() => {
    state.clear();
    setShowAll(false);
    setSort(TV_SORT);
  }, [state]);
  const closeSearch = useCallback(() => {
    setSearching(false);
    state.change({ query: "" });
  }, [state]);
  const seeAll = useCallback(
    (shelf: ShelfView) => {
      const { status, shelf: own, sort: order } = shelf.filter;
      state.change({ statuses: status ? [status] : [], shelves: own ? [own] : [] });
      if (order) setSort(order);
      setShowAll(true);
    },
    [state],
  );
  const startSelecting = useCallback(() => {
    const el = lastCover();
    const appid = el?.getAttribute("data-game");
    if (appid && !sel.selected.has(appid)) sel.toggle(appid);
  }, [sel]);

  const commands = useMemo(() => tvLibraryCommands(openSearch, () => setPanel(true), startSelecting), [openSearch, startSelecting]);
  useCommands("library", commands);
  usePrompts("page", promptsFor("library", { searching, selecting, grid: mode === "grid" || inGrid }));

  usePadAction(
    "pad-x",
    () => {
      const stop = focusedStop();
      if (!stop) return false;
      if (selecting) sel.toggle(stop.appid);
      else void actions.upNext(stop.appid, !queued.has(stop.appid));
      return true;
    },
    { enabled: view !== null },
  );
  usePadAction(
    "pad-x-hold",
    () => {
      const stop = focusedStop();
      if (!stop) return false;
      if (!selecting) sel.toggle(stop.appid);
      return true;
    },
    { enabled: view !== null },
  );
  usePadAction(
    "pad-y",
    () => {
      if (searching || selecting) return true;
      if (mode === "grid" || document.activeElement?.closest("[data-grid]")) setPanel(true);
      else openSearch();
      return true;
    },
    { enabled: view !== null },
  );
  usePadAction(
    "back",
    () => {
      if (selecting) {
        sel.clear();
        return true;
      }
      if (searching) {
        closeSearch();
        return true;
      }
      if (mode === "grid") {
        leaveBrowse();
        return true;
      }
      if (document.activeElement?.closest("[data-grid]")) {
        const rows = Array.from(document.querySelectorAll<HTMLElement>("[data-nav-row]:not([data-columns])"));
        rows[rows.length - 1]?.querySelector<HTMLElement>("[data-focus-key]")?.focus();
        return true;
      }
      return false;
    },
    { enabled: view !== null },
  );
  usePadAction(
    "pad-up",
    () => {
      if (!document.activeElement?.closest(".m-bulk")) return false;
      lastCover()?.focus();
      return true;
    },
    { enabled: selecting },
  );

  if (!view) return <LibraryFallback message={error} onRetry={retry} />;
  const grid = (
    <TvGrid tiles={tiles} selected={sel.selected} selecting={selecting} start={mode === "grid" || !shelves || shelves.shelves.length === 0} letters={sort === TV_SORT} onActivate={activate} />
  );
  const matchLabel = chips.length ? tp(tiles.length, "{} match", "{} matches") : "";
  return (
    <div ref={ref} className="lbtv" data-screen-label="Library" data-mode={mode} onFocusCapture={(e) => setInGrid(!!(e.target as HTMLElement).closest?.("[data-grid]"))}>
      <header className="lbtv-head" hidden={mode === "search"}>
        <h1 className="lbtv-title">{mode === "shelves" ? t("Library") : t("All games")}</h1>
        <span className="lbtv-count">{mode === "shelves" ? view.title : chips.length ? matchLabel : view.title}</span>
        {mode === "shelves" && <TvStoreMarks stores={view.filters.stores.map((s) => s.value)} label={view.sub} />}
        <span className="lbtv-tools">
          <Button icon="magnifying-glass" onClick={openSearch}>
            {t("Search")}
          </Button>
          <Button icon="faders" onClick={() => setPanel(true)}>
            {chips.length ? t("Filters · {}", chips.length) : t("Filters")}
          </Button>
        </span>
      </header>
      {mode === "shelves" && ready && view.band.length > 0 && <TvBand band={view.band} />}
      {ready && mode !== "search" && (
        <TvSavedViews
          library={view}
          saved={saved}
          now={{ filters, sort, mode: "grid" }}
          onApply={(v) => {
            saved.setActive(v?.id ?? null);
            if (!v) {
              leaveBrowse();
              return;
            }
            state.change({ ...v.filters });
            setSort(v.sort);
            setShowAll(true);
          }}
        />
      )}
      {!ready && <div className="lbtv-busy" aria-busy="true" />}
      {ready && mode === "search" && (
        <TvSearch query={filters.query} onQuery={(query) => state.change({ query })} results={tiles} onActivate={activate} onShow={() => setSearching(false)} onClose={closeSearch} />
      )}
      {ready && mode === "grid" && (
        <>
          <ActiveChips chips={chips} onRemove={(chip) => state.change(withoutChip(filters, chip))} onClear={leaveBrowse} />
          {grid}
          {tiles.length === 0 && (
            <div className="lbtv-empty">
              {view.texts.empty_filtered}
              <Button variant="ghost" onClick={leaveBrowse}>
                {view.texts.clear_all}
              </Button>
            </div>
          )}
        </>
      )}
      {ready && mode === "shelves" && (
        <>
          {shelves && <Shelves shelves={shelves} selected={sel.selected} selecting={selecting} onActivate={activate} onSeeAll={seeAll} />}
          <section className="lbtv-shelf" aria-label={t("All games")}>
            <div className="lbtv-shelf-head">
              <h2 className="lbtv-shelf-title">{t("All games")}</h2>
              <span className="lbtv-shelf-count">{tiles.length}</span>
            </div>
            {grid}
          </section>
        </>
      )}
      {panel && (
        <TvFilters
          view={view}
          filters={filters}
          anyActive={chips.length > 0}
          onChange={state.change}
          onClear={leaveBrowse}
          sort={sort}
          onSort={setSort}
          collapsed={state.prefs.collapsed}
          onFold={state.fold}
          onCreateShelf={actions.createShelf}
          onDeleteShelf={(n) => void actions.deleteShelf(n)}
          onClose={() => setPanel(false)}
        />
      )}
      {selecting && <LibraryBulkBar count={sel.selected.size} shelves={view.filters.shelves} notGames={onlyStatus(filters) === "notgame"} onClear={sel.clear} onAction={(a) => void actions.bulk([...sel.selected], a)} />}
    </div>
  );
}
