export const AWAY_EVENT = "moth-away";

/** Sets `<html data-away>` while Moth is hidden or not the focused window, so ambient animation can stand still (see fx.css). */
export function trackAway(): () => void {
  const root = document.documentElement;
  const update = () => {
    if (document.hidden || !document.hasFocus()) root.setAttribute("data-away", "");
    else root.removeAttribute("data-away");
    document.dispatchEvent(new Event(AWAY_EVENT));
  };
  update();
  window.addEventListener("focus", update);
  window.addEventListener("blur", update);
  document.addEventListener("visibilitychange", update);
  return () => {
    window.removeEventListener("focus", update);
    window.removeEventListener("blur", update);
    document.removeEventListener("visibilitychange", update);
    root.removeAttribute("data-away");
  };
}
