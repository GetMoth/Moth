import type { LaunchFailure } from "../bindings/LaunchFailure";
import type { UmuHelp } from "../bindings/UmuHelp";
import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { RewindScope } from "../bindings/RewindScope";
import type { FirstRunAction, KeyCtx, LayerId, PadAction, RewindAction } from "./keymap";
import type { PromptRegistry } from "../pad/promptRegistry";
import type { Registry } from "./store";
import type { Screen } from "./screens";

export type Command = {
  id: string;
  label: string;
  sub?: string;
  icon?: string;
  leading?: ReactNode;
  hint?: string;
  keywords?: ReadonlyArray<string>;
  run: () => void;
};

export type InboxAction = { id: string; label: string; icon?: string; primary?: boolean; run: () => void };

/** One line under an item that groups several problems (the last sync's), each with its own next step. */
export type InboxRow = { id: string; chip: string; label: string; text: string; action: InboxAction | null };

export type InboxItem = {
  id: string;
  kind: string;
  icon: string;
  tone?: string;
  title: string;
  sub?: string;
  leading?: ReactNode;
  labelled?: boolean;
  /** Information only: shown in the list, not counted as something that needs a decision. */
  info?: boolean;
  actions: ReadonlyArray<InboxAction>;
  rows?: ReadonlyArray<InboxRow>;
};

export type PaletteController = { move: (d: 1 | -1) => void; run: () => void };
export type RewindController = { act: (action: RewindAction) => void };
export type FirstRunController = { act: (action: FirstRunAction) => void };

export type DialogRequest = { kind: "swap" } | { kind: "log"; appid?: string; timer?: boolean } | { kind: "add"; query?: string } | { kind: "place"; group: string } | { kind: "unmatched"; id: string } | { kind: "remember"; id: string; option: string } | { kind: "same"; appid: string } | { kind: "art"; appid: string } | { kind: "sent-report"; id: string } | { kind: "send-report"; problem?: string } | { kind: "shortcuts" } | { kind: "coming" } | { kind: "start"; appid: string; name: string; file: string; folder: string } | { kind: "how"; appid: string; name: string } | { kind: "umu"; help: UmuHelp } | { kind: "wontstart"; failure: LaunchFailure } | { kind: "winsupport" } | { kind: "remoteplay"; id: number };

/** Returns false to let the next handler down try; anything else counts as handled. */
export type PadHandler = () => boolean | void;
export type TvTabsHandler = (d: 1 | -1) => boolean | void;

export type GoOptions = { tab?: string };

export type ShellApi = {
  screen: Screen;
  revision: number;
  bumpRevision: () => void;
  game: string | null;
  openGame: (appid: string) => void;
  closeGame: () => void;
  dialog: DialogRequest | null;
  openDialog: (d: DialogRequest) => void;
  closeDialog: () => void;
  rewindScope: RewindScope | null;
  openRewind: (scope: RewindScope) => void;
  closeRewind: () => void;
  /** `tab` asks the screen to open on one of its tabs (Year: `sessions`). The screen reads it with `requestedTab` while mounting and then calls `clearTab`. */
  go: (screen: Screen, options?: GoOptions) => void;
  requestedTab: (screen: Screen) => string | null;
  clearTab: () => void;
  /** Changes on every `go`, so a screen that is already open can react to a new tab or section request. */
  navToken: number;
  palette: { open: boolean; show: () => void; hide: () => void; toggle: () => void; setController: (c: PaletteController | null) => void };
  inbox: { open: boolean; toggle: () => void; hide: () => void };
  profile: { open: boolean; toggle: () => void; hide: () => void };
  commands: Registry<Command>;
  inboxItems: Registry<InboxItem>;
  /** The layer Escape would close next, kept in state so the prompt bar follows it. */
  topLayer: LayerId | null;
  prompts: PromptRegistry;
  layers: { register: (id: LayerId, close: () => void) => () => void; onRegister: (fn: () => void) => () => void };
  /** LT / RT: pages register previous / next tab, row, time or page-jump handlers; the newest registration answers first. */
  tvTabs: { register: (handler: TvTabsHandler) => () => void };
  /** Pages and dialogs bind the named controller actions; the newest registration answers first. */
  padBinds: { register: (action: PadAction, handler: PadHandler, first?: boolean) => () => void; has: (action: PadAction) => boolean };
  /** What the key map sees right now; the controller layer reads it so both input paths share one context. */
  keyCtx: () => KeyCtx;
  rewind: { setController: (c: RewindController | null) => void };
  firstRun: { setController: (c: FirstRunController | null) => void };
};

export const ShellContext = createContext<ShellApi | null>(null);

export function useShell(): ShellApi {
  const api = useContext(ShellContext);
  if (!api) throw new Error("useShell() must be used inside <ShellProvider>.");
  return api;
}

const fields = (...parts: unknown[]) => JSON.stringify(parts);
export const commandSig = (c: Command) => fields(c.id, c.label, c.sub, c.hint, c.icon, c.keywords);
export const inboxSig = (i: InboxItem) => fields(i.id, i.kind, i.icon, i.tone, i.title, i.sub, i.actions.map((a) => [a.id, a.label, a.icon, a.primary]), i.rows?.map((r) => [r.id, r.chip, r.label, r.text, r.action?.label]));

function useStable<T extends { id: string }>(items: ReadonlyArray<T>, sig: (item: T) => string, wrap: (item: T, latest: () => ReadonlyArray<T>) => T): ReadonlyArray<T> {
  const latest = useRef(items);
  useEffect(() => {
    latest.current = items;
  });
  const key = items.map(sig).join("\u0001");
  const [read] = useState(() => () => latest.current);
  return useMemo(() => items.map((item) => wrap(item, read)), [key, read]); // eslint-disable-line react-hooks/exhaustive-deps
}

const byId = <T extends { id: string }>(latest: () => ReadonlyArray<T>, id: string) => latest().find((x) => x.id === id);

export function useCommands(key: string, commands: ReadonlyArray<Command>) {
  const { commands: reg } = useShell();
  const stable = useStable(commands, commandSig, (c, latest) => ({ ...c, run: () => byId(latest, c.id)?.run() }));
  useEffect(() => {
    reg.set(key, stable);
  }, [reg, key, stable]);
  useEffect(() => () => reg.delete(key), [reg, key]);
}

export function useInboxItems(key: string, items: ReadonlyArray<InboxItem>) {
  const { inboxItems: reg } = useShell();
  const stable = useStable(items, inboxSig, (item, latest) => ({
    ...item,
    actions: item.actions.map((a) => ({ ...a, run: () => byId(latest, item.id)?.actions.find((x) => x.id === a.id)?.run() })),
    rows: item.rows?.map((r) => ({ ...r, action: r.action && { ...r.action, run: () => byId(latest, item.id)?.rows?.find((x) => x.id === r.id)?.action?.run() } })),
  }));
  useEffect(() => {
    reg.set(key, stable);
  }, [reg, key, stable]);
  useEffect(() => () => reg.delete(key), [reg, key]);
}

export function useLayer(id: LayerId, open: boolean, close: () => void) {
  const { layers } = useShell();
  const latest = useRef(close);
  useEffect(() => {
    latest.current = close;
  });
  useEffect(() => {
    if (!open) return;
    return layers.register(id, () => latest.current());
  }, [layers, id, open]);
}
