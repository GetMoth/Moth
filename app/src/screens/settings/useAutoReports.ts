import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { AutoReportsView } from "../../bindings/AutoReportsView";

export function useAutoReports(revision: unknown) {
  const api = useApi();
  const [view, setView] = useState<AutoReportsView | null>(null);
  const issued = useRef(0);
  /** Reads the view and rejects when it cannot, so a caller that must not guess (the confirm) can say so. */
  const fresh = useCallback(
    () => {
      const mine = ++issued.current;
      return api.getAutoReportsView().then((v) => {
        if (mine === issued.current) setView(v);
        return v;
      });
    },
    [api],
  );
  const reload = useCallback(() => fresh().then(() => undefined, () => undefined), [fresh]);
  useEffect(() => {
    void reload();
  }, [reload, revision]);
  return { view, reload, fresh };
}
