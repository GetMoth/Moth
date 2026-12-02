import { useContext, useEffect, useSyncExternalStore } from "react";
import type { MothApi } from "../api/MothApi";
import { ApiContext } from "../api/context";
import { useDisplay } from "./display";
import { useLayout } from "./layoutContext";

const known = new WeakMap<MothApi, boolean>();
const asked = new WeakSet<MothApi>();
const listeners = new Set<() => void>();

function ask(api: MothApi) {
  if (asked.has(api)) return;
  asked.add(api);
  const set = (phone: boolean) => {
    known.set(api, phone);
    listeners.forEach((l) => l());
  };
  api.getPlatformHints().then((h) => set(h.phone), () => set(false));
}

function subscribe(cb: () => void) {
  listeners.add(cb);
  return () => void listeners.delete(cb);
}

/** True on a phone build (Rust's platform hint). Until the hint arrives it follows the layout guess. */
export function usePhonePlatform(guess: boolean): boolean {
  const api = useContext(ApiContext);
  const phone = useSyncExternalStore(subscribe, () => (api ? known.get(api) : undefined), () => undefined);
  useEffect(() => {
    if (api) ask(api);
  }, [api]);
  return phone ?? guess;
}

/** The one answer to "is this the phone layout": a narrow layout, not the TV, on a phone build. */
export function usePhone(layout?: { mobile: boolean }): boolean {
  const context = useLayout();
  const mobile = (layout ?? context).mobile;
  const { tv } = useDisplay();
  const platform = usePhonePlatform(mobile);
  return mobile && !tv && platform;
}

const onResize = (cb: () => void) => {
  window.addEventListener("resize", cb);
  return () => window.removeEventListener("resize", cb);
};

/** Below 720px wide, kept current on resize and rotation; for parts that sit outside the shell's layout. */
export function useWindowNarrow(): boolean {
  return useSyncExternalStore(onResize, () => window.innerWidth < 720, () => false);
}
