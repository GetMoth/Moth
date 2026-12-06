import { t } from "../i18n/t";
import { tonightRows } from "./tonightPrompts";

export type PromptButton = "a" | "b" | "x" | "y" | "lb" | "rb" | "lt" | "rt" | "menu" | "view" | "dpad" | "left" | "right" | "rs";
export type Prompt = { button: PromptButton; label: string };

export type PromptScreen = "tonight" | "library" | "filters" | "card" | "year" | "arrange" | "settings" | "rewind" | "dialog" | "inbox" | "palette" | "menu" | "log" | "keyboard" | "choice" | "step" | "comingback" | "padlost" | "pair-choose" | "pair-showing" | "pair-step" | "pair-keypad" | "report" | "sent-report" | "sync-status" | "decisions" | "problems";

export type PromptState = {
  live?: boolean;
  paused?: boolean;
  moving?: boolean;
  /** Tonight: the focused game is already in Up next. */
  queued?: boolean;
  searching?: boolean;
  selecting?: boolean;
  /** Tonight: the focused stop's slot and part. */
  slot?: string;
  part?: string;
  /** Focus is in the All games grid rather than on a shelf. */
  grid?: boolean;
  tab?: string;
  /** Year: the names of the tabs LT and RT go to (none at either end). */
  prev?: string;
  next?: string;
  /** Year: focus is on Play your Rewind. */
  rewind?: boolean;
  /** Settings: the rows are the connector rows. */
  connectors?: boolean;
  /** Settings: focus is in a group's rows rather than the list of groups. */
  rows?: boolean;
  /** Coming back: the game is not offered Mark finished (it already is), so X does nothing. */
  finished?: boolean;
  /** Keyboard: what Menu does (the keyboard in a dialog says Done, the search keyboard Show results). */
  submit?: string;
  /** Rewind: the chapter has a list of its own (Titles), so A picks from it and the D-pad moves in it. */
  list?: boolean;
};

type Row = readonly [PromptButton, string];

const p = (rows: ReadonlyArray<Row>): Prompt[] => rows.map(([button, label]) => ({ button, label }));

/** What each button does here today. Order is the order on the bar. */
const now = (): Readonly<Record<string, ReadonlyArray<Row>>> => {
  const MENU: Row = ["menu", t("Commands")];
  const VIEW: Row = ["view", t("Notifications")];
  return {
    library: [["a", t("Open")], ["x", t("Queue")], ["y", t("Filters and search")], ["lt", t("Previous list")], ["rt", t("Next list")], ["lb", t("Plan")], ["rb", t("Stats")], MENU, VIEW],
    "library-grid": [["a", t("Open")], ["x", t("Queue · hold to select")], ["y", t("Filters and search")], ["lt", t("Page up")], ["rt", t("Page down")], ["b", t("Lists")], ["lb", t("Plan")], ["rb", t("Stats")], MENU],
    "library-search": [["a", t("Type")], ["x", t("Delete")], ["y", t("Space")], ["menu", t("Show results")], ["b", t("Close")]],
    "library-select": [["a", t("Choose")], ["x", t("Select")], ["b", t("Leave select mode")]],
    filters: [["a", t("Tick")], ["x", t("Clear filters")], ["b", t("Close")]],
    card: [["a", t("Play")], ["x", t("Queue")], ["y", t("Status")], ["lb", t("Previous section")], ["rb", t("Next section")], ["rs", t("Scroll")], ["b", t("Back")]],
    year: [["a", t("Select")], ["dpad", t("Move")], ["lt", t("Previous tab")], ["rt", t("Next tab")], ["rs", t("Scroll")], ["x", t("Arrange")], ["y", t("Log missed play")], MENU, VIEW],
    arrange: [["dpad", t("Move")], ["y", t("Reset layout")], ["a", t("Done")], ["b", t("Cancel")]],
    "year-time": [["a", t("Select")], ["dpad", t("Bars")], ["lt", t("Previous tab")], ["rt", t("Next tab")], ["rs", t("Scroll")], ["x", t("Arrange")], ["y", t("Log missed play")], MENU, VIEW],
    settings: [["dpad", t("Group")], ["right", t("Enter")], MENU, VIEW],
    "settings-stores": [["a", t("Reconnect")], ["y", t("Refresh")], ["b", t("Back")], MENU, VIEW],
    "settings-rows": [["a", t("Change")], ["dpad", t("Move")], ["b", t("Back")], MENU, VIEW],
    "rewind-list": [["a", t("Show first")], ["dpad", t("Move")], ["x", t("Pause")], ["lb", t("Previous section")], ["rb", t("Next section")], ["lt", t("Back 5")], ["rt", t("Forward 5")], ["b", t("Close")]],
    rewind: [["a", t("Next")], ["x", t("Pause")], ["lb", t("Previous section")], ["rb", t("Next section")], ["lt", t("Back 5")], ["rt", t("Forward 5")], ["b", t("Close")]],
    dialog: [["a", t("Choose")], ["dpad", t("Move")], ["b", t("Cancel")]],
    inbox: [["a", t("Choose")], ["dpad", t("Move")], ["view", t("Close")], ["b", t("Close")]],
    palette: [["a", t("Run")], ["dpad", t("Move")], ["y", t("Search")], ["menu", t("Close")], ["b", t("Close")]],
    menu: [["a", t("Choose")], ["dpad", t("Move")], ["b", t("Close")]],
    log: [["a", t("Choose")], ["dpad", t("Move")], ["menu", t("Save")], ["b", t("Cancel")]],
    choice: [["a", t("Choose")], ["dpad", t("Move")], ["b", t("Close")]],
    step: [["a", t("Change")], ["dpad", t("Move")], ["menu", t("Done")], ["b", t("Close")]],
    comingback: [["a", t("Choose")], ["dpad", t("Move")], ["x", t("Mark finished")], ["b", t("Not now")]],
    "comingback-finished": [["a", t("Choose")], ["dpad", t("Move")], ["b", t("Not now")]],
    padlost: [["a", t("Dismiss")]],
    "pair-choose": [["a", t("Select")], ["dpad", t("Move")], ["b", t("Close")]],
    "pair-showing": [["y", t("New code")], ["b", t("Cancel")]],
    "pair-step": [["a", t("Select")], ["dpad", t("Move")], ["b", t("Back")]],
    "pair-keypad": [["a", t("Type")], ["b", t("Delete")], ["y", t("Join")], ["right", t("Move")]],
    report: [["a", t("Send")], ["y", t("Save to file")], ["b", t("Close")], ["right", t("Move")]],
    "sent-report": [["a", t("Open")], ["y", t("Save to file")], ["b", t("Close")], ["right", t("Move")]],
    "sync-status": [["a", t("Open")], ["y", t("Sync now")], ["x", t("Pair a device")], ["dpad", t("Move")], ["b", t("Back")]],
    decisions: [["a", t("Choose")], ["y", t("Use suggestion")], ["dpad", t("Move")], ["b", t("Later")]],
    problems: [["a", t("Open")], ["x", t("Send a report")], ["dpad", t("Move")], ["b", t("Collapse")]],
    keyboard: [["a", t("Type")], ["x", t("Delete")], ["y", t("Space")], ["menu", t("Show results")], ["b", t("Close")]],
  };
};

/** Year's tab rows name the tab they go to, and drop a side that has no neighbour. Play your Rewind replaces Select while it has focus. */
function year(rows: ReadonlyArray<Row>, state: PromptState): ReadonlyArray<Row> {
  return rows.flatMap((row): Row[] => {
    if (row[0] === "lt") return state.tab === undefined ? [row] : state.prev ? [["lt", state.prev]] : [];
    if (row[0] === "rt") return state.tab === undefined ? [row] : state.next ? [["rt", state.next]] : [];
    if (row[0] === "a" && state.rewind) return [["a", t("Play your monthly recap")]];
    return [row];
  });
}

function variant(screen: PromptScreen, state: PromptState): string {
  if (screen === "library" && state.searching) return "library-search";
  if (screen === "library" && state.selecting) return "library-select";
  if (screen === "library" && state.grid) return "library-grid";
  if (screen === "year" && state.tab === "time") return "year-time";
  if (screen === "settings" && state.rows && state.connectors) return "settings-stores";
  if (screen === "settings" && state.rows) return "settings-rows";
  if (screen === "rewind" && state.list) return "rewind-list";
  if (screen === "comingback" && state.finished) return "comingback-finished";
  return screen;
}

/** The prompt bar for a screen: only what the controller does now. */
export function promptsFor(screen: PromptScreen, state: PromptState = {}): Prompt[] {
  if (screen === "tonight") return p(tonightRows(state));
  const table = now();
  const rows = table[variant(screen, state)] ?? table[screen] ?? [];
  if (screen === "keyboard" && state.submit) return p(rows.map((row): Row => (row[0] === "menu" ? ["menu", state.submit!] : row)));
  return p(screen === "year" ? year(rows, state) : rows);
}

/** First run: A presses the focused button (Continue, Start), B and LB go back, RB goes on where the screen allows it, X swaps a pick on First three. */
export function firstRunPrompts(step: string | null, can: { back: boolean; next: boolean }): Prompt[] {
  if (step === "stores" || step === "sources") {
    const rows: Row[] = [["a", t("Connect")], ["x", t("Pair a device")], ["y", t("Skip for now")], ["dpad", t("Move")]];
    if (can.back) rows.push(["b", t("Back")]);
    return p(rows);
  }
  if (step === "profile" || step === "steam_library") {
    const rows: Row[] = [["a", t("Choose")], ["y", t("Skip for now")], ["dpad", t("Move")]];
    if (can.back) rows.push(["b", t("Back")]);
    if (can.next) rows.push(["rb", t("Next")]);
    return p(rows);
  }
  const rows: Row[] = [["a", t("Choose")]];
  if (step === "first_three") rows.push(["x", t("Swap pick")]);
  rows.push(["dpad", t("Move")]);
  if (can.back) rows.push(["b", t("Back")]);
  if (can.next) rows.push(["rb", t("Next")]);
  return p(rows);
}

/** Which prompt screen a layer shows. Dialogs share one list; a page registers its own through `usePrompts`. */
export function screenForLayer(layer: string): PromptScreen {
  if (layer === "inbox" || layer === "palette" || layer === "rewind" || layer === "choice" || layer === "comingback" || layer === "padlost") return layer;
  if (layer === "game") return "card";
  if (layer === "profile") return "menu";
  if (layer === "log") return "log";
  return "dialog";
}

export const promptSignature = (prompts: ReadonlyArray<Prompt>): string => prompts.map((q) => `${q.button}:${q.label}`).join("|");
