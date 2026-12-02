import { useCallback, useEffect, useRef } from "react";
import { useApi } from "../../api";
import { VIEW_KEYS, prefetchView } from "../../shell/viewCache";

export const WARM_DWELL_MS = 120;

/** Handlers that fetch a game's card once the pointer rests on its tile or the tile takes focus, so the sheet opens with content. */
export function useWarmCard(appid: string) {
  const api = useApi();
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const cancel = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
  }, []);
  useEffect(() => cancel, [cancel]);
  const onPointerEnter = useCallback(() => {
    cancel();
    timer.current = setTimeout(() => prefetchView(api, VIEW_KEYS.card(appid), () => api.getGameCard(appid)), WARM_DWELL_MS);
  }, [api, appid, cancel]);
  const onFocus = useCallback(() => prefetchView(api, VIEW_KEYS.card(appid), () => api.getGameCard(appid)), [api, appid]);
  return { onPointerEnter, onPointerLeave: cancel, onFocus };
}
