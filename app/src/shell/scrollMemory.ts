/** Where each screen was scrolled to when the person left it, for this session only. */
const saved = new Map<string, number>();

const TRIES = 30;
/** Frames (about a second) after the restore during which the browser may not move the page to keep content in place. */
const SETTLE = 60;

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

type RestoreWindow = Pick<Window, "scrollTo" | "requestAnimationFrame" | "cancelAnimationFrame" | "innerHeight">;
type RestoreDocument = { documentElement: Pick<HTMLElement, "scrollHeight"> & { style: Pick<CSSStyleDeclaration, "overflowAnchor"> } };

/**
 * Scrolls to `y` once the page is tall enough to reach it: a screen loads its rows after it mounts, so the first
 * frames can still be too short and would clamp the position. Gives up after a short wait; `cancel` stops it early.
 *
 * Scroll anchoring is off from the start until about a second after the scroll. `y` was read with the screen fully
 * loaded, so it is right once the screen has loaded again. A windowed list (`useWindowed`) makes the page tall enough
 * before the parts above it have all arrived (the Library's saved views row is 50 px); with anchoring on, the browser
 * then moved the page down by what arrived above, to keep the rows on screen where they were, and the Library came
 * back 50 px off.
 */
export function scrollWhenReachable(y: number, win: RestoreWindow, doc: RestoreDocument): () => void {
  if (y <= 0) return () => {};
  const style = doc.documentElement.style;
  const before = style.overflowAnchor;
  style.overflowAnchor = "none";
  let done = false;
  const release = () => {
    if (done) return;
    done = true;
    style.overflowAnchor = before;
  };
  let left = TRIES;
  let settle = SETTLE;
  let id = 0;
  const wait = () => {
    if (settle-- <= 0) release();
    else id = win.requestAnimationFrame(wait);
  };
  const step = () => {
    const reachable = doc.documentElement.scrollHeight - win.innerHeight;
    if (reachable >= y || left-- <= 0) {
      win.scrollTo({ top: Math.min(y, Math.max(0, reachable)) });
      id = win.requestAnimationFrame(wait);
      return;
    }
    id = win.requestAnimationFrame(step);
  };
  id = win.requestAnimationFrame(step);
  return () => {
    win.cancelAnimationFrame(id);
    release();
  };
}
