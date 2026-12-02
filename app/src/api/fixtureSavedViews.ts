import type { SavedFilters } from "../bindings/SavedFilters";
import type { SavedView } from "../bindings/SavedView";
import type { SavedViewsChange } from "../bindings/SavedViewsChange";
import type { SavedViewsView } from "../bindings/SavedViewsView";
import type { ViewMode } from "../bindings/ViewMode";

const none: SavedFilters = { statuses: [], shelves: [], times: [], stores: [], platforms: [], genres: [], features: [], query: "" };

function count(f: SavedFilters): number {
  const n = f.statuses.length + f.shelves.length + f.times.length + f.stores.length + f.platforms.length + f.genres.length + f.features.length;
  return n + (f.query.trim() ? 1 : 0);
}

function row(id: string, name: string, sort: string, mode: ViewMode, filters: SavedFilters): SavedView {
  return { id, name, sort, mode, filters, filter_count: count(filters), update_label: `Update ${name}` };
}

export function savedViewsFixture() {
  let views: SavedView[] = [
    row("sv1", "Short ones", "least_left", "grid", { ...none, statuses: ["playing"], times: ["under_5", "5_to_15"] }),
    row("sv2", "Couch co-op", "a_to_z", "grid", { ...none, features: ["Co-op"] }),
    row("sv3", "Almost done", "least_left", "list", { ...none, statuses: ["playing"] }),
  ];
  const view = (): SavedViewsView => ({
    views: views.map((v) => ({ ...v })),
    all_label: "All games",
    save_label: "Save view",
    name_label: "Name this view",
    keeps_many: "Keeps your {n} filters and the sort",
    keeps_one: "Keeps your 1 filter and the sort",
    keeps_none: "Keeps the sort",
    save_new_label: "Save as new",
    rename_label: "Rename",
    delete_label: "Delete view",
    max_views: 40,
  });
  const done = (toast: string): Promise<SavedViewsChange> => Promise.resolve({ view: view(), toast, undo: "undo-saved-views" });
  const taken = (name: string, except?: string) => views.some((v) => v.id !== except && v.name.toLowerCase() === name.toLowerCase());
  const named = (raw: string, except?: string): string => {
    const name = raw.trim();
    if (!name) throw new Error("Give the view a name.");
    if (taken(name, except)) throw new Error(`You already have a view called ${name}. Pick another name.`);
    return name;
  };
  const gone = (id: string) => {
    const v = views.find((x) => x.id === id);
    if (!v) throw new Error("That view is gone.");
    return v;
  };
  return {
    getSavedViews: () => Promise.resolve(view()),
    saveView: (name: string, sort: string, mode: ViewMode, filters: SavedFilters) => {
      const clean = named(name);
      views = [...views, row(`sv${Date.now()}`, clean, sort, mode, filters)];
      return done(`Saved view ${clean}.`);
    },
    updateView: (id: string, sort: string, mode: ViewMode, filters: SavedFilters) => {
      const v = gone(id);
      views = views.map((x) => (x.id === id ? row(id, v.name, sort, mode, filters) : x));
      return done(`Updated ${v.name}.`);
    },
    renameView: (id: string, name: string) => {
      const v = gone(id);
      const clean = named(name, id);
      views = views.map((x) => (x.id === id ? row(id, clean, v.sort, v.mode, v.filters) : x));
      return done(`Renamed to ${clean}.`);
    },
    deleteView: (id: string) => {
      const v = gone(id);
      views = views.filter((x) => x.id !== id);
      return done(`Deleted ${v.name}. Your games are untouched.`);
    },
    orderViews: (ids: string[]) => {
      const first = ids.map((id) => views.find((v) => v.id === id)).filter((v): v is SavedView => !!v);
      views = [...first, ...views.filter((v) => !ids.includes(v.id))];
      return done("Moved views.");
    },
  };
}
