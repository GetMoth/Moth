import { useSyncExternalStore } from "react";

function subscribe(notify: () => void) {
  window.addEventListener("resize", notify);
  const zoom = new MutationObserver(notify);
  zoom.observe(document.documentElement, { attributes: true, attributeFilter: ["style"] });
  return () => {
    window.removeEventListener("resize", notify);
    zoom.disconnect();
  };
}

const uiZoom = () => Number.parseFloat(document.documentElement.style.getPropertyValue("--ui-zoom")) || 1;

const windowSize = () => {
  const z = uiZoom();
  return `${window.innerWidth / z}x${window.innerHeight / z}`;
};

/** The window's size in the page's own pixels (the shell zooms the whole page by `--ui-zoom`), read again on every resize or zoom change. */
export function useWindowSize(): { w: number; h: number } {
  const [w = 1440, h = 900] = useSyncExternalStore(subscribe, windowSize, () => "1440x900").split("x").map(Number);
  return { w, h };
}
