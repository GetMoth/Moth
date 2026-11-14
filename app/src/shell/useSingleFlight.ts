import { useCallback, useRef, useState } from "react";

/** One request at a time: a second call while the first is pending is ignored, so a double click or Enter cannot save twice. */
export function useSingleFlight() {
  const [busy, setBusy] = useState(false);
  const flying = useRef(false);
  const once = useCallback(async <T,>(run: () => Promise<T>): Promise<T | undefined> => {
    if (flying.current) return undefined;
    flying.current = true;
    setBusy(true);
    try {
      return await run();
    } finally {
      flying.current = false;
      setBusy(false);
    }
  }, []);
  return { busy, once };
}
