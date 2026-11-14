import { useMemo, useRef, useState } from "react";
import type { LibraryView } from "../../bindings/LibraryView";
import type { SavedView } from "../../bindings/SavedView";
import type { SortRanks } from "../../bindings/SortRanks";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Input } from "../../components/Input";
import { useLineNav } from "../../pad/useLineNav";
import { useCommands } from "../../shell/context";
import { NO_FILTERS, visibleTiles } from "./filtering";
import { filterCount, keepsLabel, sameAs, type Current, type SavedViewsState } from "./useSavedViews";
import { t } from "../../i18n/t";

type Naming = { kind: "save" } | { kind: "rename"; view: SavedView };

/** Saved views on a TV: a row of large chips above the shelves. A applies one; the Commands menu saves, renames, moves and deletes. */
export function TvSavedViews({ library, saved, now, onApply }: { library: LibraryView; saved: SavedViewsState; now: Current; onApply: (v: SavedView | null) => void }) {
  const root = useRef<HTMLDivElement>(null);
  useLineNav(root, "x");
  const [naming, setNaming] = useState<Naming | null>(null);
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const { views, active } = saved;
  const chosen = views?.views.find((v) => v.id === active) ?? null;
  const commands = useMemo(() => {
    if (!views) return [];
    const out = [];
    if (views.views.length < views.max_views && (chosen ? !sameAs(chosen, now) : filterCount(now.filters) > 0))
      out.push({ id: "sv-save", label: `${views.save_label}…`, icon: "plus", run: () => (setName(""), setError(null), setNaming({ kind: "save" })) });
    if (chosen && !sameAs(chosen, now)) out.push({ id: "sv-update", label: chosen.update_label, icon: "arrows-clockwise", run: () => saved.update(chosen.id, now) });
    if (chosen) {
      const ids = views.views.map((v) => v.id);
      const i = ids.indexOf(chosen.id);
      const swap = (j: number) => {
        const next = [...ids];
        [next[i], next[j]] = [next[j]!, next[i]!];
        saved.order(next);
      };
      out.push({ id: "sv-rename", label: `${views.rename_label} ${chosen.name}…`, icon: "pencil-simple", run: () => (setName(chosen.name), setError(null), setNaming({ kind: "rename", view: chosen })) });
      if (i > 0) out.push({ id: "sv-left", label: t("Move {} left", chosen.name), icon: "arrow-left", run: () => swap(i - 1) });
      if (i < ids.length - 1) out.push({ id: "sv-right", label: t("Move {} right", chosen.name), icon: "arrow-right", run: () => swap(i + 1) });
      out.push({ id: "sv-delete", label: `${views.delete_label} ${chosen.name}`, icon: "trash", run: () => saved.remove(chosen.id) });
    }
    return out;
  }, [views, chosen, now, saved]);
  useCommands("saved-views", commands);
  if (!views || views.views.length === 0) return null;
  const count = (v: SavedView) => visibleTiles(library.tiles, v.filters, v.sort as keyof SortRanks).length;
  const submit = async () => {
    if (!naming) return;
    const ok = naming.kind === "rename" ? await saved.rename(naming.view.id, name, setError) : await saved.save(name, now, setError);
    if (ok) setNaming(null);
  };
  return (
    <>
      <div ref={root} className="pad-days pad-finish sv-tv" role="radiogroup" aria-label={t("Saved views")}>
        <button type="button" role="radio" className="pad-day sv-tv-chip" data-line-item="" aria-checked={!active} onClick={() => onApply(null)}>
          <span className="pad-day-top">{views.all_label}</span>
          <span className="pad-day-sub">{visibleTiles(library.tiles, NO_FILTERS, now.sort as keyof SortRanks).length}</span>
        </button>
        {views.views.map((v) => (
          <button key={v.id} type="button" role="radio" className="pad-day sv-tv-chip" data-line-item="" aria-checked={v.id === active} onClick={() => onApply(v)}>
            <span className="pad-day-top">{v.name}</span>
            <span className="pad-day-sub">{count(v)}</span>
          </button>
        ))}
      </div>
      {naming && (
        <Dialog
          title={naming.kind === "rename" ? views.rename_label : views.save_label}
          onClose={() => setNaming(null)}
          actions={
            <>
              <Button variant="ghost" onClick={() => setNaming(null)}>
                {t("Cancel")}
              </Button>
              <Button disabled={!name.trim()} onClick={() => void submit()}>
                {naming.kind === "rename" ? views.rename_label : views.save_label}
              </Button>
            </>
          }
        >
          <Input label={views.name_label} value={name} maxLength={60} onChange={(e) => setName(e.target.value)} hint={error ?? (naming.kind === "save" ? keepsLabel(views, filterCount(now.filters)) : undefined)} />
        </Dialog>
      )}
    </>
  );
}
