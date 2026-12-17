import { createLoop, observeSize } from "../loop";
import type { PerfTier } from "../perf";
import { cleanBox, cleanCss, readMessage, type FromWorker } from "./guard";
import { animStart, artBitmap, artOf, ceilingAbove, chipsNear, geometry, roomBeside, inlineStyle, marks, pageRects, paintedShape, rects, siblingTilt, textBoxes, type HostGeometry, type MarkArgs, type TextArgs } from "./probe";

export type FxSlot = "card" | "sky" | "mark";

export type FxProps = { n?: number; size?: number; pad?: number; rgb?: string; behind?: boolean; over?: boolean; rim?: boolean; steam?: boolean; still?: boolean };


type Instance = {
  host: HTMLElement;
  canvases: Map<number, HTMLCanvasElement>;
  nextSub: number;
  done: boolean;
  restart: () => void;
  unwatch: (() => void) | null;
};

type Link = { port: MessagePort; frame: HTMLIFrameElement; slots: Set<string>; live: Map<number, Instance> };

const links = new Map<string, Promise<Link | null>>();
let ids = 0;

/** Starts the sandbox frame and worker for one effect source, once; null when the frame or the source fails to start. */
function boot(source: string): Promise<Link | null> {
  const known = links.get(source);
  if (known) return known;
  for (const [other, link] of links) {
    links.delete(other);
    void link.then((l) => l && close(l));
  }
  const started = new Promise<Link | null>((resolve) => {
    const frame = document.createElement("iframe");
    frame.setAttribute("sandbox", "allow-scripts");
    frame.setAttribute("aria-hidden", "true");
    frame.tabIndex = -1;
    frame.src = `${import.meta.env.BASE_URL}fx-frame.html`;
    Object.assign(frame.style, { position: "fixed", width: "0", height: "0", border: "0", visibility: "hidden", pointerEvents: "none" });
    const { port1, port2 } = new MessageChannel();
    const link: Link = { port: port1, frame, slots: new Set(), live: new Map() };
    let booted = false;
    const fromFrame = (e: MessageEvent) => {
      if (e.source !== frame.contentWindow) return;
      const kind = (e.data as { kind?: string } | null)?.kind;
      if (kind === "fx-ready" && !booted) {
        booted = true;
        frame.contentWindow?.postMessage({ kind: "boot", source, port: port2 }, "*", [port2]);
      }
      if (kind === "fx-error") {
        console.warn("theme effect failed", String((e.data as { message?: unknown }).message).slice(0, 500));
        window.removeEventListener("message", fromFrame);
        if (links.get(source) === started) links.delete(source);
        close(link);
        resolve(null);
      }
    };
    window.addEventListener("message", fromFrame);
    port1.onmessage = (e: MessageEvent<unknown>) => {
      const m = readMessage(e.data);
      if (!m) return;
      if (m.k === "ready") {
        window.removeEventListener("message", fromFrame);
        m.slots.forEach((s) => link.slots.add(s));
        resolve(link);
        return;
      }
      handle(link, m);
    };
    document.body.append(frame);
  });
  links.set(source, started);
  return started;
}

/** Ends a booted source: its port, and the frame, whose document owns the worker, so removing it stops the worker too. */
function close(link: Link) {
  link.port.onmessage = null;
  link.port.close();
  link.frame.remove();
  link.live.clear();
}

function handle(link: Link, m: Exclude<FromWorker, { k: "ready" }>) {
  const inst = link.live.get(m.id);
  if (!inst) return;
  switch (m.k) {
    case "restart":
      inst.done = false;
      inst.restart();
      break;
    case "done":
      inst.done = true;
      break;
    case "none":
      inst.done = true;
      for (const el of inst.canvases.values()) el.remove();
      inst.canvases.clear();
      link.live.delete(m.id);
      break;
    case "style": {
      const el = inst.canvases.get(m.sub);
      const { dataFx, ...css } = m.css;
      if (el) Object.assign(el.style, css);
      if (el && dataFx) el.dataset.fx = dataFx;
      break;
    }
    case "dropsubs":
      for (const [n, el] of inst.canvases)
        if (n !== 0 && (!m.subs || m.subs.includes(n))) {
          el.remove();
          inst.canvases.delete(n);
        }
      break;
    case "watch":
      inst.unwatch?.();
      inst.unwatch = watch(inst.host, m.root, () => link.port.postMessage({ k: "changed", id: m.id }));
      break;
    case "ask":
      void answer(inst, m.kind, m.args).then(
        ([data, transfer]) => link.port.postMessage({ k: "reply", q: m.q, data }, transfer),
        () => link.port.postMessage({ k: "reply", q: m.q, data: null }),
      );
      break;
    case "error":
      console.warn("theme effect failed", m.message);
      break;
  }
}

/** Tells the worker, at most every 120 ms, that the layout under the root (or the host) changed. */
function watch(host: HTMLElement, root: string | null, notify: () => void): () => void {
  const scope = root ? host.closest(root) : host;
  if (!scope) return () => undefined;
  let timer = 0;
  const soon = () => {
    if (!timer) timer = window.setTimeout(() => ((timer = 0), notify()), 120);
  };
  const ro = new ResizeObserver(soon);
  ro.observe(scope);
  const mo = new MutationObserver(soon);
  mo.observe(scope, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["class", "style", "data-state"] });
  return () => {
    window.clearTimeout(timer);
    ro.disconnect();
    mo.disconnect();
  };
}

/** The worker's questions about the page, answered from the DOM it cannot see. */
async function answer(inst: Instance, kind: string, args: Record<string, unknown>): Promise<[unknown, Transferable[]]> {
  const { host } = inst;
  switch (kind) {
    case "sub": {
      const box = cleanBox(args.box);
      const main = inst.canvases.get(0);
      if (!box || !main || inst.canvases.size > 16) return [null, []];
      const { dataFx, ...css } = cleanCss(args.css) ?? {};
      const el = canvasEl(dataFx ?? main.dataset.fx ?? "");
      Object.assign(el.style, { left: `${box.x}px`, top: `${box.y}px`, width: `${box.w}px`, height: `${box.h}px`, zIndex: main.style.zIndex }, css);
      const under = args.under === true;
      if (under) main.before(el);
      else [...inst.canvases.values()].reduce((a, b) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? b : a)).after(el);
      const sub = ++inst.nextSub;
      inst.canvases.set(sub, el);
      const canvas = el.transferControlToOffscreen();
      return [{ canvas, sub }, [canvas]];
    }
    case "closest":
      return [(args.sel as string[]).map((s) => host.closest(s) !== null), []];
    case "has":
      return [(args.sel as string[]).map((s) => host.querySelector(s) !== null), []];
    case "attr": {
      const el = host.closest(args.sel as string);
      return [el?.getAttribute(args.name as string) ?? null, []];
    }
    case "css": {
      const cs = getComputedStyle(host);
      return [(args.names as string[]).map((n) => cs.getPropertyValue(n).trim()), []];
    }
    case "text":
      return [textBoxes(host, args as TextArgs), []];
    case "rects":
      return [rects(host, args as { root?: string | null; sel: string }), []];
    case "page":
      return [pageRects(host, args as { sel: string; limit?: number }), []];
    case "marks":
      return [marks(host, args as MarkArgs), []];
    case "painted":
      return [paintedShape(host), []];
    case "tilt":
      return [siblingTilt(host, new Set(inst.canvases.values())), []];
    case "viewport":
      return [{ w: window.innerWidth, h: window.innerHeight }, []];
    case "beside":
      return [roomBeside(host, args as { x: number; y: number; w: number; h: number }), []];
    case "chips":
      return [chipsNear(host, args as { x: number; y: number; w: number; h: number; pad: number }), []];
    case "ceiling":
      return [ceilingAbove(host, args as { x: number; y: number; w: number; h: number }), []];
    case "artsrc":
      return [artOf(host), []];
    case "inline":
      return [inlineStyle(host, args as { sel: string; prop: string }), []];
    case "anim":
      return [animStart(host, args as { root?: string | null; name: string }), []];
    case "art": {
      const bmp = await artBitmap(host);
      return [bmp, bmp ? [bmp] : []];
    }
    default:
      return [null, []];
  }
}

function canvasEl(fx: string): HTMLCanvasElement {
  const el = document.createElement("canvas");
  el.setAttribute("aria-hidden", "true");
  el.dataset.fx = fx;
  Object.assign(el.style, { position: "absolute", pointerEvents: "none" });
  return el;
}

export type Mounted = { pulse: (v: number) => void; dispose: () => void };

/** Puts one effect instance in `host`, just before `anchor`: a canvas handed to the pack's worker, driven by the shared frame loop. */
export function mountEffect(source: string, slot: FxSlot, host: HTMLElement, anchor: Element, props: FxProps, pulse: number, tier: PerfTier, fx: string): Mounted {
  const id = ++ids;
  const pad = props.pad ?? 24;
  const el = canvasEl(fx);
  Object.assign(
    el.style,
    slot === "sky"
      ? { left: "0", top: "0", width: "100%", height: "100%" }
      : { left: `${-pad}px`, top: `${-pad}px`, width: `calc(100% + ${2 * pad}px)`, height: `calc(100% + ${2 * pad}px)`, zIndex: props.behind ? "-1" : "0" },
  );
  host.insertBefore(el, anchor);
  const canvas = el.transferControlToOffscreen();
  let link: Link | null = null;
  let disposed = false;
  const inst: Instance = { host, canvases: new Map([[0, el]]), nextSub: 0, done: true, restart: () => undefined, unwatch: null };
  const loop = createLoop(
    el,
    (t) => {
      if (inst.done || !link) return false;
      tick(link, id, t);
    },
    () => link?.port.postMessage({ k: "resume", id }),
  );
  inst.restart = loop.restart;
  const sizeOf = (): HostGeometry => geometry(host);
  let last = "";
  const stopSize = observeSize(host, () => {
    const g = sizeOf();
    const key = JSON.stringify(g);
    if (!link || key === last) return;
    last = key;
    link.port.postMessage({ k: "host", id, host: g });
  });
  void boot(source).then((l) => {
    if (disposed || !l) return;
    link = l;
    l.live.set(id, inst);
    const g = sizeOf();
    last = JSON.stringify(g);
    l.port.postMessage({ k: "add", id, slot, canvas, props, pulse, tier, dpr: Math.min(2, window.devicePixelRatio || 1), host: g }, [canvas]);
  });
  return {
    pulse: (v) => link?.port.postMessage({ k: "pulse", id, pulse: v }),
    dispose: () => {
      disposed = true;
      loop.dispose();
      stopSize();
      inst.unwatch?.();
      link?.port.postMessage({ k: "drop", id });
      link?.live.delete(id);
      for (const c of inst.canvases.values()) c.remove();
    },
  };
}

const queued = new Map<Link, Array<[number, number]>>();

/** Frame ticks from every instance in one animation frame travel to the worker as one message. */
function tick(link: Link, id: number, t: number) {
  let list = queued.get(link);
  if (!list) {
    list = [];
    queued.set(link, list);
    queueMicrotask(() => {
      queued.delete(link);
      link.port.postMessage({ k: "tick", ts: list });
    });
  }
  list.push([id, t]);
}
