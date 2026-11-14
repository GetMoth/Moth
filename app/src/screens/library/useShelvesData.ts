import { useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { LibraryShelves } from "../../bindings/LibraryShelves";
import { useShell } from "../../shell/context";

/** The TV Library's shelves; they refetch whenever the Library changes (the shell revision), and an older answer never replaces a newer one. */
export function useShelvesData(enabled: boolean): { shelves: LibraryShelves | null; failed: boolean } {
  const api = useApi();
  const { revision } = useShell();
  const [shelves, setShelves] = useState<LibraryShelves | null>(null);
  const [failed, setFailed] = useState(false);
  const issued = useRef(0);

  useEffect(() => {
    if (!enabled) return;
    const id = ++issued.current;
    api.getLibraryShelves().then(
      (next) => {
        if (id !== issued.current) return;
        setShelves(next);
        setFailed(false);
      },
      () => {
        if (id === issued.current) setFailed(true);
      },
    );
  }, [api, revision, enabled]);

  return { shelves, failed };
}
