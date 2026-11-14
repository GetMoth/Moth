import { useCallback, useMemo, useState } from "react";
import type { LibraryTile } from "../../bindings/LibraryTile";

/** Only games still on screen count as selected, so a bulk action never reaches a hidden pick. */
export function useSelection(visible: ReadonlyArray<LibraryTile>) {
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const selected = useMemo(() => new Set(visible.filter((t) => picked.has(t.appid)).map((t) => t.appid)), [visible, picked]);
  const toggle = useCallback((appid: string) => {
    setPicked((p) => {
      const next = new Set(p);
      if (!next.delete(appid)) next.add(appid);
      return next;
    });
  }, []);
  const clear = useCallback(() => setPicked(new Set()), []);
  return { selected, toggle, clear };
}
