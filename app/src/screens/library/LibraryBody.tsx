import { useRef, useState, type ReactNode } from "react";
import type { LibraryTile } from "../../bindings/LibraryTile";
import type { LibraryView } from "../../bindings/LibraryView";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useFocusTrap } from "../../components/useFocusTrap";
import { useLayer } from "../../shell/context";
import { FiltersPanel } from "./FiltersPanel";
import { onlyStatus, toggled, type Chip } from "./filtering";
import { CoverGrid, ListView } from "./TileViews";
import type { useLibraryActions } from "./useLibraryActions";
import type { useLibraryState } from "./useLibraryState";
import type { useSelection } from "./useSelection";
import { t, tp } from "../../i18n/t";

export type LibraryBodyProps = {
  view: LibraryView;
  state: ReturnType<typeof useLibraryState>;
  chips: ReadonlyArray<Chip>;
  tiles: ReadonlyArray<LibraryTile>;
  sel: ReturnType<typeof useSelection>;
  mobile: boolean;
  /** Whether the Filters panel is showing: the saved pref on desktop, this visit only on a phone. */
  filtersOpen: boolean;
  onFiltersOpen: (open: boolean) => void;
  actions: ReturnType<typeof useLibraryActions>;
  onOpen: (appid: string) => void;
  onAdd?: () => void;
  onConnect?: () => void;
};

function Sheet({ onClose, children }: { onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, onClose, 0);
  useLayer("filters", true, onClose);
  return (
    <div ref={ref} className="lb-sheet" role="dialog" aria-modal="true" aria-label={t("Filters")} tabIndex={-1}>
      {children}
    </div>
  );
}

function Zero({ texts, onAdd, onConnect }: { texts: LibraryView["texts"]; onAdd?: () => void; onConnect?: () => void }) {
  return (
    <div className="lb-zero">
      <Icon name="books" size={40} />
      <h2>{texts.empty_title}</h2>
      <p>{texts.empty_body}</p>
      {onConnect && (
        <Button variant="primary" icon="plugs" onClick={onConnect}>
          {t("Connect a store")}
        </Button>
      )}
      {onAdd && (
        <Button variant="secondary" icon="plus" onClick={onAdd}>
          {texts.add_game}
        </Button>
      )}
    </div>
  );
}

function Empty({ view, onClear }: { view: LibraryView; onClear: () => void }) {
  return (
    <div className="lb-empty">
      {view.texts.empty_filtered}
      <Button variant="ghost" onClick={onClear}>
        {view.texts.clear_all}
      </Button>
    </div>
  );
}

export function LibraryBody({
  view,
  state,
  chips,
  tiles,
  sel,
  mobile,
  filtersOpen,
  onFiltersOpen,
  actions,
  onOpen,
  onAdd,
  onConnect,
}: LibraryBodyProps) {
  const [sheetFolds, setSheetFolds] = useState<string[]>([]);
  const View = state.prefs.view === "grid" ? CoverGrid : ListView;
  const only = onlyStatus(state.filters);
  const panel = (
    <>
      <FiltersPanel
        view={view}
        filters={state.filters}
        anyActive={chips.length > 0}
        onChange={state.change}
        onClear={state.clear}
        sort={state.sort}
        onSort={(sort) => state.patchPrefs({ sort })}
        collapsed={mobile ? sheetFolds : state.prefs.collapsed}
        onFold={mobile ? (id) => setSheetFolds((c) => toggled(c, id)) : state.fold}
        onCreateShelf={actions.createShelf}
        onDeleteShelf={(n) => void actions.deleteShelf(n)}
      />
      {mobile && (
        <div className="lb-sheet-foot">
          <Button
            variant="primary"
            onClick={() => onFiltersOpen(false)}
          >
            {tp(tiles.length, "Show {} game", "Show {} games")}
          </Button>
        </div>
      )}
    </>
  );
  return (
    <div className="lb-body" data-mobile={mobile}>
      {filtersOpen && mobile && (
        <div
          className="lb-sheet-scrim"
          onClick={() => onFiltersOpen(false)}
        />
      )}
      {filtersOpen &&
        (mobile ? (
          <Sheet onClose={() => onFiltersOpen(false)}>{panel}</Sheet>
        ) : (
          <div className="lb-side-slot">{panel}</div>
        ))}
      <div className="lb-main">
        {state.filters.statuses.includes("notgame") && (
          <div className="lb-note">{view.texts.not_games_note}</div>
        )}
        <View
          tiles={tiles}
          letters={mobile && state.sort === "a_to_z" && view.tiles.length >= 200}
          selected={sel.selected}
          onOpen={onOpen}
          onToggle={sel.toggle}
        />
        {view.tiles.length === 0 && chips.length === 0 && <Zero texts={view.texts} onAdd={onAdd} onConnect={onConnect} />}
        {tiles.length === 0 && chips.length > 0 && (
          <Empty view={view} onClear={state.clear} />
        )}
        <div className="lb-foot">
          {only === "wish" ? view.texts.footer_wishlist : view.texts.footer}
        </div>
      </div>
    </div>
  );
}
