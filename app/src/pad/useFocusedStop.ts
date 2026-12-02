import { useCallback, useRef, useSyncExternalStore } from "react";
import { useDisplay } from "../shell/display";
import { stopOfElement, type StopPart } from "./focusedStop";

const same = (a: StopPart | null, b: StopPart | null) => a?.slot === b?.slot && a?.appid === b?.appid && a?.part === b?.part;

/** The focus stop that has focus now (TV mode only), read from the document so the prompt bar can follow it. */
export function useFocusedStop(): StopPart | null {
  const { tv } = useDisplay();
  const last = useRef<StopPart | null>(null);
  const subscribe = useCallback((notify: () => void) => {
    const later = () => queueMicrotask(notify);
    document.addEventListener("focusin", notify);
    document.addEventListener("focusout", later);
    return () => {
      document.removeEventListener("focusin", notify);
      document.removeEventListener("focusout", later);
    };
  }, []);
  const snapshot = useCallback(() => {
    const next = tv ? stopOfElement(document.activeElement) : null;
    if (!same(last.current, next)) last.current = next;
    return last.current;
  }, [tv]);
  return useSyncExternalStore(subscribe, snapshot, () => null);
}
