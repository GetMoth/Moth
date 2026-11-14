/** Where each screen was scrolled to when the person left it, for this session only. */
const saved = new Map<string, number>();

const TRIES = 30;

export function rememberScroll(screen: string, y: number): void {
  if (y > 0) saved.set(screen, Math.round(y));
  else saved.delete(screen);
}

export function savedScroll(screen: string): number {
  return saved.get(screen) ?? 0;
}

export function forgetScroll(): void {
  saved.clear();
}

/**
 * Scrolls to `y` once the page is tall enough to reach it: a screen loads its rows after it mounts, so the first
 * frames can still be too short and would clamp the position. Gives up after a short wait; `cancel` stops it early.
 */
export function scrollWhenReachable(y: number, win: Pick<Window, "scrollTo" | "requestAnimationFrame" | "cancelAnimationFrame" | "innerHeight">, doc: Pick<Document, "documentElement">): () => void {
  if (y <= 0) return () => {};
  let left = TRIES;
  let id = 0;
  const step = () => {
    const reachable = doc.documentElement.scrollHeight - win.innerHeight;
    if (reachable >= y || left-- <= 0) {
      win.scrollTo({ top: Math.min(y, Math.max(0, reachable)) });
      return;
    }
    id = win.requestAnimationFrame(step);
  };
  id = win.requestAnimationFrame(step);
  return () => win.cancelAnimationFrame(id);
}
