import { useEffect, useState } from "react";

const MAX = 2;

/** How much larger than 1 the system text size makes a 100px font (Android's font scale reaches the page as text zoom). */
export function readTextScale(probe: { getBoundingClientRect: () => { height: number } }): number {
  const height = probe.getBoundingClientRect().height;
  return height > 0 ? Math.min(MAX, Math.max(1, height / 100)) : 1;
}

export function useTextScale(enabled: boolean): number {
  const [scale, setScale] = useState(1);
  useEffect(() => {
    if (!enabled || typeof document === "undefined") return;
    const probe = document.createElement("span");
    probe.setAttribute("aria-hidden", "true");
    probe.style.cssText = "position:absolute;visibility:hidden;pointer-events:none;font:100px/1 sans-serif;";
    probe.textContent = "M";
    document.body.appendChild(probe);
    const measure = () => setScale(readTextScale(probe));
    measure();
    window.addEventListener("resize", measure);
    document.addEventListener("visibilitychange", measure);
    return () => {
      window.removeEventListener("resize", measure);
      document.removeEventListener("visibilitychange", measure);
      probe.remove();
    };
  }, [enabled]);
  return scale;
}
