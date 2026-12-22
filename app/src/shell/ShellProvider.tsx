import { useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { RewindScope } from "../bindings/RewindScope";
import { ApiContext } from "../api/context";
import { onCoverUrlsRefreshed } from "../api/covers";
import { onCoverFlagsChanged } from "../components/coverImage";
import { ShellContext, commandSig, inboxSig, type Command, type DialogRequest, type GoOptions, type InboxItem, type FirstRunController, type PadHandler, type PaletteController, type RewindController, type ShellApi, type TvTabsHandler } from "./context";
import { LAYER_ORDER, NON_MODAL_LAYERS, useKeyMap, type KeyCtx, type LayerId, type PadAction } from "./keymap";
import { isScreen, type Screen } from "./screens";
import { Registry } from "./store";
import { VIEW_KEYS, forgetMatching, forgetViews } from "./viewCache";
import { peekDetail, peekSection, wantDetail, wantSection } from "../screens/settings/target";
import { rememberScroll, savedScroll, scrollWhenReachable } from "./scrollMemory";
import { PromptRegistry } from "../pad/promptRegistry";
import { openWhenLoaded } from "./lazyLoad";
import { screenParts } from "./screenParts";

const PAGES = ["tonight", "library", "year"] as const;

function screenFromHash(): Screen {
  const h = typeof location === "undefined" ? "" : location.hash.slice(1);
  return isScreen(h) ? h : "tonight";
}

function devParam(name: string): string | null {
  return (import.meta.env.DEV || import.meta.env.VITE_BENCH === "1") && typeof location !== "undefined" ? new URLSearchParams(location.search).get(name) : null;
}

function devDialog(): DialogRequest | null {
  const kind = devParam("dialog");
  return kind === "swap" || kind === "log" || kind === "add" ? { kind } : null;
}

export function ShellProvider({ initialScreen, captureKeys = true, children }: { initialScreen?: Screen; captureKeys?: boolean; children: ReactNode }) {
  const [screen, setScreen] = useState<Screen>(initialScreen ?? screenFromHash);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [inboxOpen, setInboxOpen] = useState(false);
  const [profileOpen, setProfileOpen] = useState(false);
  const [rewindScope, setRewindScope] = useState<RewindScope | null>(null);
  const [revision, setRevision] = useState(0);
  const [game, setGame] = useState<string | null>(() => devParam("card"));
  const [dialog, setDialog] = useState<DialogRequest | null>(devDialog);
  const bumpRevision = useCallback(() => setRevision((r) => r + 1), []);
  const openGame = useCallback((appid: string) => setGame(appid), []);
  const closeGame = useCallback(() => setGame(null), []);
  const openDialog = useCallback((d: DialogRequest) => setDialog(d), []);
  const closeDialog = useCallback(() => setDialog(null), []);
  const closeRewind = useCallback(() => setRewindScope(null), []);

  useLayoutEffect(() => onCoverFlagsChanged(bumpRevision), [bumpRevision]);

  const backend = useContext(ApiContext);
  useEffect(() => {
    if (!backend) return;
    const offTray = backend.onTrayAction((action) => openDialog({ kind: action }));
    const offLive = backend.onLiveChanged(bumpRevision);
    const offDay = backend.onDayChanged(bumpRevision);
    const offCovers = onCoverUrlsRefreshed(bumpRevision);
    const offInstalled = backend.onInstalledChanged(() => forgetMatching(backend, (k) => k === VIEW_KEYS.library));
    const offData = backend.onDataChanged(() => {
      forgetViews(backend);
      bumpRevision();
    });
    return () => {
      offTray();
      offLive();
      offDay();
      offCovers();
      offInstalled();
      offData();
    };
  }, [backend, openDialog, bumpRevision]);

  const [commands] = useState(() => new Registry<Command>(commandSig));
  const [inboxItems] = useState(() => new Registry<InboxItem>(inboxSig));
  const [prompts] = useState(() => new PromptRegistry());
  const [topLayer, setTopLayer] = useState<LayerId | null>(null);
  const layerMap = useRef(new Map<LayerId, () => void>());
  const paletteController = useRef<PaletteController | null>(null);
  const rewindController = useRef<RewindController | null>(null);
  const firstRunController = useRef<FirstRunController | null>(null);
  const setFirstRunController = useCallback((c: FirstRunController | null) => {
    firstRunController.current = c;
  }, []);
  const setPaletteController = useCallback((c: PaletteController | null) => {
    paletteController.current = c;
  }, []);
  const setRewindController = useCallback((c: RewindController | null) => {
    rewindController.current = c;
  }, []);
  const paletteOpenRef = useRef(false);
  useEffect(() => {
    paletteOpenRef.current = paletteOpen;
  }, [paletteOpen]);

  const layerListeners = useRef(new Set<() => void>());
  const onLayerRegister = useCallback((fn: () => void) => {
    layerListeners.current.add(fn);
    return () => void layerListeners.current.delete(fn);
  }, []);
  const tabHandlers = useRef<TvTabsHandler[]>([]);
  const registerTabs = useCallback((handler: TvTabsHandler) => {
    tabHandlers.current.push(handler);
    return () => {
      tabHandlers.current = tabHandlers.current.filter((h) => h !== handler);
    };
  }, []);
  const padHandlers = useRef(new Map<PadAction, PadHandler[]>());
  const padFirst = useRef(new Set<PadHandler>());
  const registerPad = useCallback((action: PadAction, handler: PadHandler, first = false) => {
    padHandlers.current.set(action, [...(padHandlers.current.get(action) ?? []), handler]);
    if (first) padFirst.current.add(handler);
    return () => {
      padFirst.current.delete(handler);
      padHandlers.current.set(action, (padHandlers.current.get(action) ?? []).filter((h) => h !== handler));
    };
  }, []);
  const hasPad = useCallback((action: PadAction) => (padHandlers.current.get(action)?.length ?? 0) > 0, []);
  const padBinds = useMemo(() => ({ register: registerPad, has: hasPad }), [registerPad, hasPad]);
  const screenRef = useRef(screen);
  useEffect(() => {
    screenRef.current = screen;
  }, [screen]);

  const register = useCallback((id: LayerId, close: () => void) => {
    const syncTop = () => setTopLayer(LAYER_ORDER.find((l) => layerMap.current.has(l)) ?? null);
    layerMap.current.set(id, close);
    syncTop();
    layerListeners.current.forEach((fn) => fn());
    return () => {
      if (layerMap.current.get(id) === close) layerMap.current.delete(id);
      syncTop();
    };
  }, []);

  const hidePalette = useCallback(() => setPaletteOpen(false), []);
  const hideInbox = useCallback(() => setInboxOpen(false), []);
  const hideProfile = useCallback(() => setProfileOpen(false), []);

  const showPalette = useCallback(() => {
    setInboxOpen(false);
    setProfileOpen(false);
    setPaletteOpen(true);
  }, []);

  const openRewind = useCallback((scope: RewindScope) => {
    setGame(null);
    setPaletteOpen(false);
    setInboxOpen(false);
    setProfileOpen(false);
    setRewindScope(scope);
  }, []);

  const wantedTab = useRef<{ screen: Screen; tab: string } | null>(null);
  const requestedTab = useCallback((from: Screen) => (wantedTab.current?.screen === from ? wantedTab.current.tab : null), []);
  const clearTab = useCallback(() => {
    wantedTab.current = null;
  }, []);

  const [navToken, setNavToken] = useState(0);
  const stopRestore = useRef<() => void>(() => {});
  const goTicket = useRef(0);
  const aimRef = useRef(screen);
  useEffect(
    () => () => {
      goTicket.current++;
      stopRestore.current();
      if (aimRef.current === "settings" && screenRef.current !== "settings") {
        wantSection(null);
        wantDetail(null);
      }
    },
    [],
  );
  const switchTo = useCallback((next: Screen, options?: GoOptions) => {
    setNavToken((n) => n + 1);
    stopRestore.current();
    const from = screenRef.current;
    if (next !== from) rememberScroll(from, window.scrollY);
    wantedTab.current = options?.tab ? { screen: next, tab: options.tab } : null;
    setScreen(next);
    if (initialScreen === undefined) history.replaceState(history.state, "", `#${next}`);
    setPaletteOpen(false);
    setInboxOpen(false);
    setProfileOpen(false);
    if (window.scrollY > 0) window.scrollTo({ top: 0 });
    stopRestore.current = next !== from && !options?.tab && !peekSection() && !peekDetail() ? scrollWhenReachable(savedScroll(next), window, document) : () => {};
  }, [initialScreen]);
  const go = useCallback(
    (next: Screen, options?: GoOptions) => {
      const ticket = ++goTicket.current;
      aimRef.current = next;
      if (next !== "settings") {
        wantSection(null);
        wantDetail(null);
      }
      openWhenLoaded(screenParts(next), () => {
        if (ticket === goTicket.current) switchTo(next, options);
      });
    },
    [switchTo],
  );

  useEffect(() => (paletteOpen ? register("palette", hidePalette) : undefined), [paletteOpen, register, hidePalette]);
  useEffect(() => (inboxOpen ? register("inbox", hideInbox) : undefined), [inboxOpen, register, hideInbox]);
  useEffect(() => (profileOpen ? register("profile", hideProfile) : undefined), [profileOpen, register, hideProfile]);

  const getKeyCtx = useCallback<() => KeyCtx>(
    () => ({
      paletteOpen: paletteOpenRef.current,
      rewindOpen: layerMap.current.has("rewind"),
      togglePalette: () => (paletteOpenRef.current ? hidePalette() : showPalette()),
      openPalette: showPalette,
      closeTopLayer: () => {
        const id = LAYER_ORDER.find((l) => layerMap.current.has(l));
        if (id) layerMap.current.get(id)?.();
      },
      movePalette: (d) => paletteController.current?.move(d),
      runPalette: () => paletteController.current?.run(),
      rewind: (action) => rewindController.current?.act(action),
      firstRunOpen: firstRunController.current !== null,
      firstRun: (action) => firstRunController.current?.act(action),
      layerOpen: layerMap.current.size > 0,
      modalOpen: [...layerMap.current.keys()].some((l) => !NON_MODAL_LAYERS.has(l)),
      topLayer: LAYER_ORDER.find((l) => layerMap.current.has(l)) ?? null,
      toggleInbox: () => {
        setProfileOpen(false);
        setInboxOpen((o) => !o);
      },
      page: (d) => {
        const i = PAGES.indexOf(aimRef.current as (typeof PAGES)[number]);
        const next = PAGES[i + d];
        if (i >= 0 && next) go(next);
      },
      tvTab: (d) => {
        for (const h of [...tabHandlers.current].reverse()) if (h(d) !== false) return true;
        return false;
      },
      pad: (action) => {
        const newest = [...(padHandlers.current.get(action) ?? [])].reverse();
        for (const h of [...newest.filter((x) => padFirst.current.has(x)), ...newest.filter((x) => !padFirst.current.has(x))]) if (h() !== false) return true;
        return false;
      },
      go: (screen) => go(screen),
      openLog: () => setDialog({ kind: "log" }),
      openShortcuts: () => setDialog({ kind: "shortcuts" }),
    }),
    [hidePalette, showPalette, go],
  );
  useKeyMap(getKeyCtx, captureKeys);

  const layers = useMemo(() => ({ register, onRegister: onLayerRegister }), [register, onLayerRegister]);
  const tvTabs = useMemo(() => ({ register: registerTabs }), [registerTabs]);
  const palette = useMemo(() => ({ open: paletteOpen, show: showPalette, hide: hidePalette, toggle: () => (paletteOpen ? hidePalette() : showPalette()), setController: setPaletteController }), [paletteOpen, showPalette, hidePalette, setPaletteController]);
  const inbox = useMemo(() => ({ open: inboxOpen, toggle: () => { setProfileOpen(false); setInboxOpen((o) => !o); }, hide: hideInbox }), [inboxOpen, hideInbox]);
  const profile = useMemo(() => ({ open: profileOpen, toggle: () => { setInboxOpen(false); setProfileOpen((o) => !o); }, hide: hideProfile }), [profileOpen, hideProfile]);
  const rewind = useMemo(() => ({ setController: setRewindController }), [setRewindController]);
  const firstRun = useMemo(() => ({ setController: setFirstRunController }), [setFirstRunController]);

  const api = useMemo<ShellApi>(
    () => ({
      screen,
      revision,
      bumpRevision,
      game,
      openGame,
      closeGame,
      dialog,
      openDialog,
      closeDialog,
      rewindScope,
      openRewind,
      closeRewind,
      go,
      requestedTab,
      clearTab,
      navToken,
      palette,
      inbox,
      profile,
      commands,
      inboxItems,
      topLayer,
      prompts,
      layers,
      tvTabs,
      padBinds,
      keyCtx: getKeyCtx,
      rewind,
      firstRun,
    }),
    [screen, revision, bumpRevision, game, openGame, closeGame, dialog, openDialog, closeDialog, rewindScope, openRewind, closeRewind, go, requestedTab, clearTab, navToken, commands, inboxItems, topLayer, prompts, layers, tvTabs, palette, inbox, profile, padBinds, getKeyCtx, rewind, firstRun],
  );

  return <ShellContext.Provider value={api}>{children}</ShellContext.Provider>;
}
