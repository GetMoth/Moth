import { useEffect } from "react";
import { useApi } from "../api";

/** Reads the phone's play history when the app opens and each time it comes back to the front. A no-op off the phone. */
export function usePhoneUsage(): void {
  const api = useApi();
  useEffect(() => {
    const read = () => void api.syncPhoneUsage().catch(() => undefined);
    read();
    const onShow = () => {
      if (document.visibilityState === "visible") read();
    };
    document.addEventListener("visibilitychange", onShow);
    return () => document.removeEventListener("visibilitychange", onShow);
  }, [api]);
}
