import { useContext, useEffect, useLayoutEffect, useMemo, useState, type ReactNode } from "react";
import { setFlatCovers } from "../components/coverImage";
import { ApiContext } from "../api/context";
import { DisplayContext } from "./display";
import { displayMode, usePrefs } from "./prefs";
import { detectTv, tvScale, type DisplayMode } from "./tv";
import { useAutoPad } from "./useAutoPad";
import { usePhonePlatform } from "./usePhonePlatform";
import type { PadSource } from "../pad/padSource";

export type DisplayProviderProps = {
  children: ReactNode;
  initialMode?: DisplayMode;
  ua?: string;
  search?: string;
  applyToDocument?: boolean;
  /** Tests: skip asking the backend whether this is a Steam Deck. */
  deck?: boolean;
  /** Tests: where controller readings come from. */
  padSource?: PadSource;
};

function useZoom(tv: boolean, textScale: number, enabled: boolean, deck: boolean) {
  useEffect(() => {
    if (!enabled) return;
    const el = document.documentElement;
    const apply = () => {
      const zoom = tv ? tvScale(window.innerWidth, textScale, deck) : textScale;
      if (zoom === 1) el.style.removeProperty("--ui-zoom");
      else el.style.setProperty("--ui-zoom", String(zoom));
    };
    if (tv) el.setAttribute("data-tv", "1");
    if (tv && deck) el.setAttribute("data-deck", "1");
    apply();
    if (tv) window.addEventListener("resize", apply);
    return () => {
      window.removeEventListener("resize", apply);
      el.removeAttribute("data-tv");
      el.removeAttribute("data-deck");
      el.style.removeProperty("--ui-zoom");
    };
  }, [tv, textScale, enabled, deck]);
}

function useDeck(override: boolean | undefined): boolean {
  const api = useContext(ApiContext);
  const [deck, setDeck] = useState(false);
  useEffect(() => {
    if (override !== undefined || !api) return;
    let live = true;
    api.getPlatformHints().then((h) => live && setDeck(h.deck), () => {});
    return () => {
      live = false;
    };
  }, [api, override]);
  return override ?? deck;
}

export function DisplayProvider({ children, initialMode = "auto", ua, search, applyToDocument = true, deck: deckOverride, padSource }: DisplayProviderProps) {
  const [chosen, setMode] = useState<DisplayMode>(initialMode);
  const { prefs } = usePrefs();
  const mode = prefs.screen === "auto" ? chosen : displayMode(prefs.screen);
  const deck = useDeck(deckOverride);
  const byDevice = detectTv(mode, ua ?? navigator.userAgent, search ?? location.search, deck);
  const phonePlatform = usePhonePlatform(false);
  const byPad = useAutoPad(mode === "auto" && !byDevice && !phonePlatform, padSource);
  const tv = byDevice || byPad;
  useZoom(tv, prefs.text_scale, applyToDocument, deck);
  useLayoutEffect(() => {
    setFlatCovers(tv);
  }, [tv]);
  useLayoutEffect(() => () => setFlatCovers(false), []);

  const value = useMemo(() => ({ mode, setMode, tv, deck }), [mode, tv, deck]);
  return <DisplayContext.Provider value={value}>{children}</DisplayContext.Provider>;
}
