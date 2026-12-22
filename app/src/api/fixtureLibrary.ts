import type { AddGameView } from "../bindings/AddGameView";
import type { SameGameCandidates } from "../bindings/SameGameCandidates";
import type { GameCardView } from "../bindings/GameCardView";
import type { GameKindChoice } from "../bindings/GameKindChoice";
import type { LibraryChange } from "../bindings/LibraryChange";
import type { LibraryShelves } from "../bindings/LibraryShelves";
import type { LibraryTile } from "../bindings/LibraryTile";
import type { LibraryView } from "../bindings/LibraryView";
import type { LogSessionView } from "../bindings/LogSessionView";
import type { Status } from "../bindings/Status";
import type { SwapView } from "../bindings/SwapView";
import type { MothApi } from "./MothApi";

/**
 * The Library half of the dev fixture. Views are the ones
 * `moth_core::library_view::build` and `game_card::build` generated
 * (fixtures/{library,cards,dialogs}/*.json, written by moth-core's
 * `fixture_library` test; `?shared=1` takes the library where a key marks four Steam games as shared by family, and
 * `&cardScene=balatro-shared` its card). Changes only flip flags on those views: tile and
 * card fields, shelf membership. Band and facet counts do not follow, and a
 * game with no generated card answers `card: null`. Only imported behind
 * `import.meta.env.DEV`.
 */

import { inLang } from "./fixtureLang";
import { wishPricesFixture } from "./fixtureWishPrices";
const libraries = import.meta.glob<LibraryView>("./fixtures/library/*.json", { eager: true, import: "default" });
const cardFiles = import.meta.glob<GameCardView>("./fixtures/cards/*.json", { eager: true, import: "default" });
const dialogFiles = import.meta.glob<unknown>("./fixtures/dialogs/*.json", { eager: true, import: "default" });

function pick<T>(files: Record<string, T>, dir: string, name: string): T {
  const found = (dir === "dialogs" ? (inLang<unknown>(name) as T | null) : null) ?? files[`./fixtures/${dir}/${name}.json`];
  if (!found) throw new Error(`fixture ${dir}/${name} is missing; run moth-core's tests`);
  return found;
}

interface Model {
  library: LibraryView;
  shelves: LibraryShelves;
  cards: Map<string, GameCardView>;
}

const SCENES = { library: "default", cards: ["silksong", "disco-never", "hades-finished", "pentiment-late", "balatro-endless", "dead-cells-dropped", "hades-ii-wishlist", "replaced-wishlist"] };

/** DEV only: `?games=200` pads the Library with copies of its tiles, to look at a library of the real size. */
export function paddedGames(): number {
  const n = typeof location === "undefined" ? 0 : Number(new URLSearchParams(location.search).get("games"));
  return n > 0 ? Math.min(Math.floor(n), 5000) : 0;
}

export const PADDED_APPID_BASE = 9_000_000;

/** DEV only: `?stress=1` gives two tiles very long names, one without spaces. */
function stress(library: LibraryView): void {
  if (typeof location === "undefined" || !new URLSearchParams(location.search).get("stress")) return;
  const [a, b] = library.tiles;
  if (a) a.name = "Supercalifragilisticexpialidocious_Adventure_Of_The_Extraordinarily_Long_Named_Game";
  if (b) b.name = "The Extraordinarily Long Named Game Of The Year Edition Remastered Deluxe Definitive Collection Volume 2";
}

/** A Library game with no card file of its own borrows one of the same status (Hades' finished card otherwise), under its own id and name. */
function standIn(m: Pick<Model, "library">, appid: string): GameCardView | null {
  const tile = m.library.tiles.find((t) => t.appid === appid);
  if (!tile) return null;
  const all = Object.values(cardFiles);
  const like = all.find((c) => c.header.status === tile.status && !c.header.live) ?? pick(cardFiles, "cards", "hades-finished");
  const card = structuredClone(like);
  card.appid = appid;
  card.header.appid = appid;
  card.header.name = tile.name;
  card.header.live = false;
  return card;
}

function pad(library: LibraryView, count: number): void {
  const source = library.tiles.slice();
  if (source.length === 0) return;
  for (let i = source.length; i < count; i++) {
    const t = structuredClone(source[i % source.length]!);
    t.appid = String(PADDED_APPID_BASE + i);
    t.name = `${t.name} ${i}`;
    t.live = false;
    library.tiles.push(t);
  }
}

function initial(): Model {
  const startEmpty = typeof location !== "undefined" && new URLSearchParams(location.search).get("scene") === "library-empty";
  const shared = !startEmpty && typeof location !== "undefined" && new URLSearchParams(location.search).get("shared") === "1";
  const library = (startEmpty || shared ? null : inLang<LibraryView>("library")) ?? structuredClone(pick(libraries, "library", startEmpty ? "empty" : shared ? "shared" : SCENES.library));
  pad(library, paddedGames());
  stress(library);
  const cardScene = typeof location === "undefined" ? null : new URLSearchParams(location.search).get("cardScene");
  const cards = new Map([...SCENES.cards, ...(cardScene ? [cardScene] : [])].map((n) => (n === "silksong" ? inLang<GameCardView>("card") : null) ?? structuredClone(pick(cardFiles, "cards", n))).map((c) => [c.appid, c]));
  const shelves = structuredClone(pick(libraries as unknown as Record<string, LibraryShelves>, "library", startEmpty ? "empty-shelves" : shared ? "shared-shelves" : "shelves"));
  return { library, shelves, cards };
}

function clone(m: Model): Model {
  return { library: structuredClone(m.library), shelves: structuredClone(m.shelves), cards: new Map([...m.cards].map(([k, v]) => [k, structuredClone(v)])) };
}

const statusKeys = (t: LibraryTile): string[] =>
  t.not_game ? ["notgame"] : t.hidden ? ["hidden"] : t.wishlist ? ["wish"] : ["all", t.status, ...(t.up_next === null ? [] : ["queue"])];

function statusLabels(m: Model): Map<Status, { label: string; icon: string }> {
  const options = [...m.cards.values()].flatMap((c) => c.actions.status_options);
  return new Map(options.map((o) => [o.status, { label: o.label, icon: o.icon }]));
}

function setStatus(m: Model, appid: string, status: Status, beforeMoth = false) {
  const tile = m.library.tiles.find((t) => t.appid === appid);
  const meta = statusLabels(m).get(status);
  if (!tile || !meta) return;
  tile.status = status;
  tile.status_label = meta.label;
  tile.badge_label = meta.label;
  if (status === "finished" || status === "aside" || status === "dropped") {
    tile.up_next = null;
    tile.up_next_label = null;
  }
  tile.filter_keys = statusKeys(tile);
  const card = m.cards.get(appid);
  if (!card) return;
  card.header.status = status;
  card.header.status_label = meta.label;
  card.header.status_icon = meta.icon;
  for (const o of card.actions.status_options) o.current = o.status === status;
  card.actions.finished_before_moth = status === "finished" ? beforeMoth : null;
}

function setUpNext(m: Model, appid: string, on: boolean) {
  const tile = m.library.tiles.find((t) => t.appid === appid);
  if (!tile) return;
  const last = Math.max(0, ...m.library.tiles.map((t) => t.up_next ?? 0));
  tile.up_next = on ? (tile.up_next ?? last + 1) : null;
  tile.up_next_label = tile.up_next === null ? null : `#${tile.up_next}`;
  tile.filter_keys = statusKeys(tile);
  for (const shelf of m.shelves.shelves) for (const c of shelf.covers) if (c.appid === appid) c.up_next_label = tile.up_next_label;
  const action = m.cards.get(appid)?.actions.up_next;
  if (!action) return;
  const labels = (flag: boolean) => [...m.cards.values()].find((c) => c.actions.up_next?.on === flag)?.actions.up_next?.long_label;
  action.on = on;
  action.long_label = labels(on) ?? action.long_label;
}

function setHidden(m: Model, appid: string, hidden: boolean) {
  const tile = m.library.tiles.find((t) => t.appid === appid);
  if (!tile) return;
  tile.hidden = hidden;
  tile.filter_keys = statusKeys(tile);
  const card = m.cards.get(appid);
  if (card) card.actions.hidden = hidden;
  recountStatuses(m);
}

function recountStatuses(m: Model) {
  for (const f of m.library.filters.statuses) {
    f.count = m.library.tiles.filter((t) => t.filter_keys.includes(f.key)).length;
    f.count_label = String(f.count);
  }
  m.library.total = m.library.tiles.filter((t) => t.filter_keys.includes("all")).length;
  m.library.title = `${m.library.total} games`;
}

/** Your call on a tile and its card; the label comes from the card's own generated copy when it has one. */
function setKind(m: Model, appid: string, choice: GameKindChoice | null) {
  const tile = m.library.tiles.find((t) => t.appid === appid);
  if (!tile) return;
  const notGame = choice === null ? tile.not_game : choice === "not_game";
  tile.not_game = notGame;
  tile.kind_label = notGame ? (tile.kind_label ?? "Marked by you") : null;
  tile.filter_keys = statusKeys(tile);
  recountStatuses(m);
  const kind = m.cards.get(appid)?.details.kind;
  if (!kind) return;
  kind.label = notGame ? (tile.kind_label ?? "Marked by you") : "Game";
  kind.actions = [{ label: notGame ? "This is a game" : "Not a game", choice: notGame ? "game" : "not_game" }, ...(choice === null ? [] : [{ label: "Let Moth decide", choice: null }])];
}

function recountShelves(m: Model) {
  for (const s of m.library.filters.shelves) s.count = m.library.tiles.filter((t) => !t.hidden && t.shelves.includes(s.value)).length;
}

function shelve(m: Model, name: string, appids: string[], on: boolean) {
  for (const t of m.library.tiles.filter((x) => appids.includes(x.appid))) {
    t.shelves = on ? [...new Set([...t.shelves, name])] : t.shelves.filter((s) => s !== name);
  }
  recountShelves(m);
}

function bulk(m: Model, appids: string[], action: Parameters<MothApi["bulkUpdate"]>[1]) {
  for (const appid of appids) {
    if (action.kind === "up_next") setUpNext(m, appid, true);
    else if (action.kind === "finished") setStatus(m, appid, "finished");
    else if (action.kind === "finished_before_moth") setStatus(m, appid, "finished", true);
    else if (action.kind === "aside" || action.kind === "playing" || action.kind === "never" || action.kind === "endless" || action.kind === "dropped") setStatus(m, appid, action.kind);
    else if (action.kind === "not_game") setKind(m, appid, "not_game");
    else if (action.kind === "is_game") setKind(m, appid, "game");
  }
  if (action.kind === "shelf") shelve(m, action.name, appids, true);
}

function setPin(card: GameCardView | undefined, lane: number | null) {
  for (const slot of card?.overview.plan?.slots ?? []) slot.on = slot.lane === lane;
}

/** English only: a game with a generated `<name>-goal` card shows that card's plan once a date is set, and its own plan again when the date is cleared. */
function setDue(card: GameCardView | undefined, due: string | null) {
  if (!card?.overview.plan) return;
  const goal = Object.entries(cardFiles).find(([path, c]) => path.endsWith("-goal.json") && c.appid === card.appid);
  if (goal && !inLang<GameCardView>("card")) {
    const from = due === null ? pick(cardFiles, "cards", goal[0].slice(goal[0].lastIndexOf("/") + 1, -"-goal.json".length)) : goal[1];
    if (from.overview.plan) card.overview.plan = structuredClone(from.overview.plan);
  }
  card.overview.plan.finish_by = due;
}

function setRelease(card: GameCardView | undefined, release: string | null) {
  if (!card?.overview.plan?.release) return;
  const from = Object.values(cardFiles).find((c) => c.appid === card.appid && c.overview.plan?.release && (c.overview.plan.release.chosen?.appid ?? null) === release && !c.overview.plan.release.chosen?.moved);
  if (from?.overview.plan) card.overview.plan = structuredClone(from.overview.plan);
}

function setAlert(card: GameCardView | undefined, on: boolean) {
  if (!card || card.actions.extra.kind !== "bell") return;
  const scene = pick(cardFiles, "cards", on ? "hades-ii-wishlist-alert" : "hades-ii-wishlist");
  card.actions.extra = structuredClone(scene.actions.extra);
}

export interface LibraryFixture {
  api: Pick<
    MothApi,
    | "getLibraryView" | "getLibraryShelves" | "getGameCard" | "getCardSessions" | "getSwapView" | "getLogSessionView" | "getAddGameView" | "setGameStatus" | "setFinishedBeforeMoth" | "setUpNext" | "moveToFront"
    | "setGameAlert" | "setGamePin" | "setGameDue" | "setGameGoal" | "fixHours" | "setMainTime" | "setLengthChoice" | "resolveStoreHours" | "createShelf" | "deleteShelf"
    | "addToShelf" | "removeFromShelf" | "bulkUpdate" | "logSession" | "addGame"
    | "setCopyOwnership" | "hideGame" | "showGameAgain" | "getAddCopyCandidates" | "addCopy" | "splitCopy"
  >;
  owns(token: string): boolean;
  undo(token: string): Promise<void>;
  setRelease(appid: string, release: string | null): void;
}

export function libraryFixture(): LibraryFixture {
  let m = initial();
  const undos = new Map<string, Model>();
  let n = 0;
  const change = (appid: string | null, edit: (next: Model, card: GameCardView | undefined) => void = () => undefined, toast: (name: string) => string = () => "Updated."): Promise<LibraryChange> => {
    const token = `fixture-lib-${++n}`;
    undos.set(token, clone(m));
    const next = clone(m);
    edit(next, appid === null ? undefined : next.cards.get(appid));
    m = next;
    const card = appid === null ? null : (m.cards.get(appid) ?? null);
    return Promise.resolve({ library: structuredClone(m.library), card: card && structuredClone(card), toast: toast(card?.header.name ?? ""), undo: token });
  };
  const noop = (appid: string) => change(appid);
  const candidates = (_appid: string, query: string): Promise<SameGameCandidates> => {
    const q = query.trim().toLowerCase();
    if (!q) return Promise.resolve(structuredClone(pick(dialogFiles, "dialogs", "same-game") as SameGameCandidates));
    const view = structuredClone(pick(dialogFiles, "dialogs", "same-game-search") as SameGameCandidates);
    const words = q.split(/\s+/);
    view.results = view.results.filter((r) => words.every((w) => r.name.toLowerCase().includes(w)));
    return Promise.resolve(view);
  };
  return {
    owns: (token) => undos.has(token),
    setRelease: (appid, release) => void change(appid, (_x, card) => setRelease(card, release)),
    undo: (token) => {
      const before = undos.get(token);
      if (!before) return Promise.reject(new Error("Nothing to undo: that change is too old or was already undone."));
      undos.delete(token);
      m = before;
      return Promise.resolve();
    },
    api: {
      getLibraryView: () => Promise.resolve(structuredClone(m.library)),
      getLibraryShelves: () => Promise.resolve(structuredClone(m.shelves)),
      getGameCard: async (appid) => {
        const card = m.cards.get(appid) ?? standIn(m, appid);
        if (!card) throw new Error(`no fixture card for ${appid}`);
        const out = structuredClone(card);
        if (out.actions.is_wishlist) {
          const deals = await wishPricesFixture().api.getDeals();
          out.price = { ...deals, items: deals.items.filter((i) => i.appid === appid) };
        }
        return out;
      },
      getCardSessions: async (appid) => {
        const card = m.cards.get(appid) ?? standIn(m, appid);
        if (!card) throw new Error(`no fixture card for ${appid}`);
        const days = structuredClone(card.sessions?.days ?? []);
        const shown = days.reduce((n, d) => n + d.sessions.length, 0);
        return { days, more_label: null, shown, total: shown };
      },
      getSwapView: () => Promise.resolve(structuredClone(pick(dialogFiles, "dialogs", "swap") as SwapView)),
      getLogSessionView: () => Promise.resolve(structuredClone(pick(dialogFiles, "dialogs", "log-session") as LogSessionView)),
      getAddGameView: (query) => {
        const q = query.trim();
        if (!q) return Promise.resolve({ ...structuredClone(pick(dialogFiles, "dialogs", "add-game") as AddGameView), query });
        const view = structuredClone(pick(dialogFiles, "dialogs", "add-game-search") as AddGameView);
        return Promise.resolve({ ...view, query, manual_name: view.blocked ? null : q, blocked: null });
      },
      setGameStatus: (appid, status, beforeMoth) => change(appid, (x) => setStatus(x, appid, status, beforeMoth === true), (name) => `${name} is now ${statusLabels(m).get(status)?.label ?? status}.`),
      setFinishedBeforeMoth: (appid, on) =>
        change(appid, (_x, card) => {
          if (card && card.actions.finished_before_moth !== null) card.actions.finished_before_moth = on;
        }),
      setUpNext: (appid, on) => change(appid, (x) => setUpNext(x, appid, on)),
      moveToFront: noop,
      setGameAlert: (appid, on) => change(appid, (_x, card) => setAlert(card, on)),
      setGamePin: (appid, lane) => change(appid, (_x, card) => setPin(card, lane)),
      setGameDue: (appid, due) => change(appid, (_x, card) => setDue(card, due)),
      setGameGoal: noop,
      fixHours: noop,
      setMainTime: (appid, hours) =>
        change(appid, (_x, card) => {
          if (!card?.overview.main_time) return;
          card.overview.main_time.hours = hours;
          card.overview.lengths = {
            parts: [{ key: "main", label: card.overview.main_time.label, hours_label: `${hours}h` }],
            source: "Main story time typed by you.",
            choice: { label: "Length that counts", selected: "main", used: "main", options: [], enabled: false, note: "Only HowLongToBeat lengths can be chosen." },
          };
        }),
      setLengthChoice: (appid, length) =>
        change(appid, (_x, card) => {
          const choice = card?.overview.lengths?.choice;
          if (!choice?.enabled) return;
          const has = (key: string) => choice.options.some((o) => o.key === key && o.hours_label !== null);
          const order = length === "complete" ? ["complete", "extras", "main"] : length === "extras" ? ["extras", "main"] : ["main"];
          choice.selected = length;
          choice.used = order.find(has) ?? "main";
        }),
      resolveStoreHours: (appid) =>
        change(appid, (_x, card) => {
          if (card) card.alerts = card.alerts.filter((a) => a.kind !== "store_hours");
        }),
      setCopyOwnership: (appid, copyAppid, kind) =>
        change(appid, (_x, card) => {
          const row = card?.details.sections.copies.rows.find((r) => r.appid === copyAppid);
          const option = card?.details.sections.copies.options.find((o) => o.key === kind);
          if (!row || !option) return;
          row.ownership = option.key;
          row.ownership_label = option.label;
          row.ownership_icon = option.icon;
        }),
      hideGame: (appid, reason) =>
        change(appid, (x, card) => {
          if (reason === "dont_want") setHidden(x, appid, true);
          else setKind(x, appid, "not_game");
          if (card) card.actions.hide_reason = reason;
        }),
      showGameAgain: (appid) =>
        change(appid, (x, card) => {
          setHidden(x, appid, false);
          setKind(x, appid, "game");
          if (card) card.actions.hide_reason = null;
        }),
      createShelf: (name) =>
        change(null, (x) => {
          if (!x.library.filters.shelves.some((s) => s.value === name)) x.library.filters.shelves.push({ value: name, label: name, count: 0 });
        }),
      deleteShelf: (name) =>
        change(null, (x) => {
          x.library.filters.shelves = x.library.filters.shelves.filter((s) => s.value !== name);
          for (const t of x.library.tiles) t.shelves = t.shelves.filter((s) => s !== name);
        }),
      addToShelf: (name, appids) => change(null, (x) => shelve(x, name, appids, true)),
      removeFromShelf: (name, appids) => change(null, (x) => shelve(x, name, appids, false)),
      bulkUpdate: (appids, action) => change(null, (x) => bulk(x, appids, action)),
      logSession: (entry) => change(entry.appid),
      addGame: () => change(null),
      getAddCopyCandidates: candidates,
      addCopy: (appid) => change(appid, () => undefined, (name) => `${name} is now linked to another game.`),
      splitCopy: (appid) => change(appid, () => undefined, (name) => `A copy is no longer counted as ${name}.`),
    },
  };
}
