export type Box = { x: number; y: number; w: number; h: number; r: number };
export type Edges = { l: number; t: number; r: number; b: number };
export type HostGeometry = { w: number; h: number; shape: Box; scale: number };

/** A border radius in pixels for a box of w × h: "12px", "50%", or the first of a pair. */
export function radiusPx(value: string, w: number, h: number): number {
  const first = value.trim().split(/\s+/)[0] ?? "";
  const n = parseFloat(first);
  if (!Number.isFinite(n)) return 0;
  return first.endsWith("%") ? (n / 100) * Math.min(w, h) : n;
}

/** The box a card effect should hug: the host when it is rounded, else its first rounded child at least three quarters of its width, else the host. */
export function hostShape(host: HTMLElement): Box {
  const hw = host.offsetWidth;
  const hh = host.offsetHeight;
  for (const el of [host, ...Array.from(host.children)]) {
    if (!(el instanceof HTMLElement) || el.tagName === "CANVAS" || el.offsetWidth < hw * 0.75) continue;
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    const r = radiusPx(getComputedStyle(el).borderTopLeftRadius, w, h);
    if (r <= 0) continue;
    const inner = el !== host;
    return { x: inner ? el.offsetLeft : 0, y: inner ? el.offsetTop : 0, w, h, r: Math.min(r, w / 2, h / 2) };
  }
  return { x: 0, y: 0, w: hw, h: hh, r: 0 };
}

/** The box specks fall into: the host's own painted or rounded shape, or a child filling most of it; `visible` is false for bare text, which gets no rim. */
export function paintedShape(host: HTMLElement): Box & { visible: boolean } {
  const hr = host.getBoundingClientRect();
  const W = host.offsetWidth || hr.width;
  const H = host.offsetHeight || hr.height;
  const k = hr.width ? W / hr.width : 1;
  const boxes = [host, ...Array.from(host.children).filter((c): c is HTMLElement => c instanceof HTMLElement && c.tagName !== "CANVAS")];
  for (const el of boxes) {
    const cs = getComputedStyle(el);
    const rc = el.getBoundingClientRect();
    if (el !== host && (rc.width < hr.width * 0.75 || rc.height < hr.height * 0.75)) continue;
    if (el !== host && (el.getAttribute("aria-hidden") === "true" || rc.left < hr.left - 1 || rc.right > hr.right + 1 || rc.top < hr.top - 1 || rc.bottom > hr.bottom + 1)) continue;
    const box = { x: (rc.left - hr.left) * k, y: (rc.top - hr.top) * k, w: rc.width * k, h: rc.height * k };
    const r = radiusPx(cs.borderTopLeftRadius, el.offsetWidth || box.w, el.offsetHeight || box.h);
    const painted = cs.backgroundImage !== "none" || !/rgba\(0, 0, 0, 0\)|transparent/.test(cs.backgroundColor) || cs.boxShadow !== "none" || parseFloat(cs.borderTopWidth) > 0;
    if (r > 0 || painted) return { ...box, r: Math.min(r, box.w / 2, box.h / 2), visible: true };
  }
  return { x: 0, y: 0, w: W, h: H, r: 0, visible: false };
}

/** Pixels on screen per layout pixel: the host's bounding box with any ancestor rotation divided out, so zoom and TV scale count and a tilted field does not. */
export function onScreenScale(host: HTMLElement): number {
  const w = host.getBoundingClientRect().width;
  if (!w || !host.offsetWidth) return 1;
  let ang = 0;
  for (let el: HTMLElement | null = host; el; el = el.parentElement) {
    const t = getComputedStyle(el).transform;
    if (t && t !== "none") ang += angleOf(t);
  }
  const span = host.offsetWidth * Math.abs(Math.cos(ang)) + host.offsetHeight * Math.abs(Math.sin(ang));
  return span ? w / span : 1;
}

function angleOf(transform: string): number {
  try {
    const m = new DOMMatrix(transform);
    return Math.atan2(m.b, m.a);
  } catch {
    return 0;
  }
}

export function geometry(host: HTMLElement): HostGeometry {
  return { w: host.offsetWidth, h: host.offsetHeight, shape: hostShape(host), scale: onScreenScale(host) };
}

/** Converts screen rects into the host's own layout pixels, measured from its top-left corner. */
function frame(host: HTMLElement) {
  const hr = host.getBoundingClientRect();
  const z = hr.width && host.offsetWidth ? host.offsetWidth / hr.width : 1;
  return (q: DOMRect | DOMRectReadOnly): Edges => ({ l: (q.left - hr.left) * z, t: (q.top - hr.top) * z, r: (q.right - hr.left) * z, b: (q.bottom - hr.top) * z });
}

const scopeOf = (host: HTMLElement, root: string | null | undefined): Element | null => (root ? host.closest(root) : host);

const runningAnimations = (root: Element) => (root.getAnimations?.({ subtree: true }) ?? []).filter((a) => a.playState === "running" && Number.isFinite(a.effect?.getComputedTiming().endTime ?? Infinity));

/** Runs `fn` with every finite running animation under `root` jumped to its end, so boxes come out where they will settle. */
function atEnd<T>(root: Element, fn: () => T): T {
  const running = runningAnimations(root);
  const saved = running.map((a) => a.currentTime);
  for (const a of running) a.currentTime = a.effect?.getComputedTiming().endTime ?? 0;
  try {
    return fn();
  } finally {
    running.forEach((a, i) => {
      a.currentTime = saved[i] ?? 0;
    });
  }
}

let metric: CanvasRenderingContext2D | null | undefined;

/** A line box is as tall as the font's ascent plus descent, far taller than the ink of big digits; this shrinks it to the ink the string draws. */
function inkOf(el: Element, text: string) {
  metric ??= document.createElement("canvas").getContext("2d");
  const cs = getComputedStyle(el);
  let ink: { fa: number; fd: number; up: number; down: number; w: number; l: number; r: number } | null = null;
  if (metric) {
    metric.font = `${cs.fontStyle} ${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
    const m = metric.measureText(text.trim());
    if (m.fontBoundingBoxAscent && m.actualBoundingBoxAscent != null) ink = { fa: m.fontBoundingBoxAscent, fd: m.fontBoundingBoxDescent, up: m.actualBoundingBoxAscent, down: m.actualBoundingBoxDescent, w: m.width, l: m.actualBoundingBoxLeft, r: m.actualBoundingBoxRight };
  }
  return (q: DOMRect): DOMRect => {
    if (!ink) return q;
    const k = q.height / (ink.fa + ink.fd);
    if (!Number.isFinite(k) || k <= 0) return q;
    const base = q.top + ink.fa * k;
    const top = Math.max(q.top, base - ink.up * k - 1);
    const bottom = Math.min(q.bottom, base + ink.down * k + 1);
    if (bottom <= top) return q;
    const one = Math.abs(ink.w * k - q.width) < 2;
    const left = one ? Math.min(q.right - 1, Math.max(q.left, q.left - ink.l * k - 1)) : q.left;
    const right = one ? Math.max(left + 1, Math.min(q.right, q.left + ink.r * k + 1)) : q.right;
    return new DOMRect(left, top, right - left, bottom - top);
  };
}

export type TextArgs = { root?: string | null; skip?: string; ink?: boolean; settle?: boolean; also?: string; faded?: boolean };

/** Every visible line of text under the root (and any `also` elements), as host-local edges. `settle` measures where running animations will end; `faded` keeps text that is only transparent (opacity 0 or visibility hidden, skipped by `checkVisibility` alone). */
export function textBoxes(host: HTMLElement, { root, skip, ink, settle, also, faded }: TextArgs): Edges[] {
  const scope = scopeOf(host, root);
  if (!scope) return [];
  const collect = () => {
    const conv = frame(host);
    const out: Edges[] = [];
    const tw = document.createTreeWalker(scope, NodeFilter.SHOW_TEXT);
    const rg = document.createRange();
    for (let n = tw.nextNode(); n; n = tw.nextNode()) {
      const el = n.parentElement;
      const text = n.textContent ?? "";
      if (!el || !text.trim() || el.closest(skip ? `canvas, ${skip}` : "canvas")) continue;
      const cs = getComputedStyle(el);
      if ((!faded && (cs.visibility === "hidden" || cs.opacity === "0")) || el.checkVisibility?.({ visibilityProperty: true }) === false) continue;
      rg.selectNodeContents(n);
      const shrink = ink ? inkOf(el, text) : (q: DOMRect) => q;
      for (const q of Array.from(rg.getClientRects?.() ?? [])) if (q.width > 1 && q.height > 1) out.push(conv(shrink(q)));
    }
    if (also)
      for (const el of Array.from(scope.querySelectorAll(also))) {
        const r = conv(el.getBoundingClientRect());
        if (r.r - r.l > 1) out.push(r);
      }
    return out;
  };
  return settle && runningAnimations(scope).length ? atEnd(scope, collect) : collect();
}

/** Boxes of the elements matching `sel` under the root, host-local. */
export function rects(host: HTMLElement, { root, sel }: { root?: string | null; sel: string }): Edges[] {
  const scope = scopeOf(host, root);
  if (!scope) return [];
  const conv = frame(host);
  return Array.from(scope.querySelectorAll(sel)).map((el) => conv(el.getBoundingClientRect()));
}

/** Boxes of matching elements anywhere on the page that are on screen, host-local; for effects that answer other lit things. */
export function pageRects(host: HTMLElement, { sel, limit = 8 }: { sel: string; limit?: number }): Edges[] {
  const conv = frame(host);
  const H = window.innerHeight;
  return Array.from(document.querySelectorAll(sel))
    .map((el) => el.getBoundingClientRect())
    .filter((r) => r.width && r.bottom > 0 && r.top < H)
    .slice(0, limit)
    .map(conv);
}

/** The angle of the first visibly turned sibling of the host (Rewind's tilt reveal), in radians. */
export function siblingTilt(host: HTMLElement, canvases: ReadonlySet<Element>): number {
  for (const el of Array.from(host.parentElement?.children ?? [])) {
    if (el === host || canvases.has(el)) continue;
    const t = getComputedStyle(el).transform;
    if (!t || t === "none") continue;
    const a = angleOf(t);
    if (Math.abs(a) > 0.004) return a;
  }
  return 0;
}

type Area = { x: number; y: number; w: number; h: number };

/** How far the nearest content to the right of the box (host-local) stands from it, within the host's grandparent row; 1e9 when nothing is there. */
export function roomBeside(host: HTMLElement, { x: X, y: Y, w: W, h: H }: Area): number {
  const row = host.parentElement?.parentElement;
  const hr = host.getBoundingClientRect();
  const conv = frame(host);
  let room = 1e9;
  if (!row || !hr.width) return room;
  for (const el of Array.from(row.querySelectorAll("*"))) {
    if (host.contains(el) || el.contains(host) || el.children.length || el.closest(".m-cover-wrap") || el instanceof SVGElement) continue;
    const r = conv(el.getBoundingClientRect());
    if (r.r <= r.l || r.b <= r.t || r.b < Y || r.t > Y + H || r.l < X + W - 1) continue;
    room = Math.min(room, r.l - X - W);
  }
  return room;
}

/** Chips, text and painted boxes in the host's grandparent row within `pad` + 12 of the box, relative to the box's top-left, each with the margin to keep from it. */
export function chipsNear(host: HTMLElement, { x: X, y: Y, w: W, h: H, pad }: Area & { pad: number }): Array<Edges & { m: number }> {
  const out: Array<Edges & { m: number }> = [];
  const row = host.parentElement?.parentElement;
  const hr = host.getBoundingClientRect();
  const conv = frame(host);
  if (!row || !hr.width) return out;
  for (const el of Array.from(row.querySelectorAll("*"))) {
    if (el.closest(".m-cover-wrap") || host.contains(el) || el.contains(host)) continue;
    const text = !el.children.length && !!el.textContent?.trim();
    if (el.children.length) {
      const cs = getComputedStyle(el);
      if (cs.backgroundColor === "rgba(0, 0, 0, 0)" && cs.borderTopWidth === "0px") continue;
    }
    const r = conv(el.getBoundingClientRect());
    if (r.r - r.l < 4 || r.b - r.t < 2 || (!text && (r.r - r.l) * (r.b - r.t) > 0.4 * W * H)) continue;
    if (r.r < X - pad - 12 || r.l > X + W + pad + 12 || r.b < Y - pad - 12 || r.t > Y + H + pad + 12) continue;
    out.push({ l: r.l - X, t: r.t - Y, r: r.r - X, b: r.b - Y, m: text ? 8 : el.closest(".m-store-bar") ? 6 : 3 });
  }
  return out;
}

/** The lowest edge of anything visibly inked above the box (a bar, a heading, a button) within 260px, relative to the box's top; -1e9 when nothing is. */
export function ceilingAbove(host: HTMLElement, { x: X, y: Y, w: W }: Area): number {
  const conv = frame(host);
  let top = -1e9;
  for (const el of Array.from(document.body.querySelectorAll("*"))) {
    if (host.contains(el) || el.contains(host)) continue;
    const r = conv(el.getBoundingClientRect());
    if (r.b > Y + 2 || r.b < Y - 260 || r.r < X - 0.15 * W || r.l > X + 1.15 * W || r.r - r.l < 2 || r.b - r.t < 2 || r.b <= top + Y) continue;
    const cs = getComputedStyle(el);
    if (cs.visibility === "hidden" || cs.opacity === "0") continue;
    const ink = (!el.children.length && !!el.textContent?.trim()) || cs.backgroundColor !== "rgba(0, 0, 0, 0)" || cs.borderBottomWidth !== "0px" || /^(IMG|svg|CANVAS|BUTTON|INPUT)$/i.test(el.tagName);
    if (ink) top = r.b - Y;
  }
  return top;
}

/** The cover art the host shows, by its image or a background-image url. */
export function artOf(host: HTMLElement): string | null {
  const img = host.querySelector<HTMLImageElement>("img.m-cover-img, img");
  if (img?.currentSrc || img?.src) return img.currentSrc || img.src;
  for (const el of [host, ...Array.from(host.querySelectorAll<HTMLElement>("button, span, div"))]) {
    const m = /url\(["']?([^"')]+)["']?\)/.exec(getComputedStyle(el).backgroundImage);
    if (m) return m[1]!;
  }
  return null;
}

const bitmaps = new Map<string, Promise<ImageBitmap | null>>();

/** The art as an ImageBitmap the worker can draw; a copy is sent each time, so the cache keeps the decoded original. */
export async function artBitmap(host: HTMLElement): Promise<ImageBitmap | null> {
  const src = artOf(host);
  if (!src) return null;
  let hit = bitmaps.get(src);
  if (!hit) {
    hit = new Promise<ImageBitmap | null>((resolve) => {
      const img = new Image();
      img.decoding = "async";
      img.crossOrigin = "anonymous";
      img.onload = () => void createImageBitmap(img).then(resolve, () => resolve(null));
      img.onerror = () => resolve(null);
      img.src = src;
    });
    bitmaps.set(src, hit);
  }
  const base = await hit;
  return base ? createImageBitmap(base) : null;
}

/** An inline style property of the first element under the host matching `sel`, or null when there is none. */
export function inlineStyle(host: HTMLElement, { sel, prop }: { sel: string; prop: string }): string | null {
  return host.querySelector<HTMLElement>(sel)?.style.getPropertyValue(prop) ?? null;
}

/** When the named CSS animation on the closest `root` (or the host) started, on the page's timeline (frame times share it); null when it is not running. */
export function animStart(host: HTMLElement, { root, name }: { root?: string | null; name: string }): number | null {
  const el = (root && host.closest<HTMLElement>(root)) || host;
  const st = el.getAnimations?.().find((a) => a instanceof CSSAnimation && a.animationName === name)?.startTime;
  return typeof st === "number" ? st : null;
}

export type MarkArgs = { root?: string | null; sel: string; keep?: string; painted?: boolean; out?: boolean; near?: Edges; max?: number; flag?: string };

/** Boxes of the elements matching `sel` under the closest root (or the whole page) that hold their own text, match `keep`, or (with `painted`) paint a background, border or shadow; host-local, `out` leaves out the host's own, `near` and `max` (an area) filter by box, `f` marks those matching `flag`. */
export function marks(host: HTMLElement, { root, sel, keep, painted, out, near, max, flag }: MarkArgs): Array<Edges & { f: boolean }> {
  const scope = (root ? host.closest(root) : null) ?? document.body;
  const conv = frame(host);
  const res: Array<Edges & { f: boolean }> = [];
  for (const el of Array.from(scope.querySelectorAll(sel))) {
    if (out && host.contains(el)) continue;
    let kept = (!!keep && el.matches(keep)) || Array.from(el.childNodes).some((c) => c.nodeType === 3 && c.textContent?.trim());
    if (!kept && painted) {
      const cs = getComputedStyle(el);
      kept = cs.backgroundImage !== "none" || (cs.backgroundColor !== "rgba(0, 0, 0, 0)" && cs.backgroundColor !== "transparent") || parseFloat(cs.borderTopWidth) > 0 || parseFloat(cs.borderLeftWidth) > 0 || cs.boxShadow !== "none";
    }
    if (!kept) continue;
    const e = conv(el.getBoundingClientRect());
    const w = e.r - e.l;
    const h = e.b - e.t;
    if (!w || (max !== undefined && (!h || w * h > max))) continue;
    if (near && (e.r < near.l || e.l > near.r || e.b < near.t || e.t > near.b)) continue;
    res.push({ ...e, f: !!flag && el.matches(flag) });
  }
  return res;
}
