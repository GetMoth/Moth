import { useEffect, type RefObject } from "react";
import { moveFocus } from "./spatialNav";
import { ARROWS } from "./tv";

export function useSpatialNav(root: RefObject<HTMLElement | null>, enabled: boolean) {
  useEffect(() => {
    if (!enabled) return;
    const onKey = (e: KeyboardEvent) => {
      const dir = ARROWS[e.key];
      const scopeRoot = root.current;
      if (!dir || !scopeRoot || e.defaultPrevented) return;
      if (moveFocus(scopeRoot, dir)) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [root, enabled]);
}
