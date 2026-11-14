import { useEffect, useRef } from "react";
import { context2d, createLoop, observeSize, type Loop } from "./loop";
import { edgeAt, heat, radiusPx } from "./horizonMath";
import { TIER_POINTS, usePerfTier } from "./perf";
import type { MothSwarmProps } from "./MothSwarm";

type Mote = { p: number; o: number; fall: number; w: number; trail: number[] };
type Flash = { p: number; t: number };

const MOTES_PER_MOTH = 5;
const TRAIL = 9;
const RIM_STEPS = 120;
const RIM_PEAK = 1.18;
const SPOT_STEPS = 8;
const TRAIL_BANDS = 3;

type Shape = { x: number; y: number; w: number; h: number; r: number; visible: boolean };

/** The box the specks fall into: the host's own shape, or a child that fills most of it (an avatar ring inside its wrapper), at that child's own position and size so the rim touches it. Text with no box of its own gets no rim, and its specks circle it on an ellipse. */
function shapeOf(host: HTMLElement, W: number, H: number): Shape {
  const hr = host.getBoundingClientRect();
  const k = host.offsetWidth ? W / hr.width : 1;
  const boxes = [host, ...Array.from(host.children).filter((c): c is HTMLElement => c instanceof HTMLElement && c.tagName !== "CANVAS")];
  for (const el of boxes) {
    const cs = getComputedStyle(el);
    const rc = el.getBoundingClientRect();
    if (el !== host && (rc.width < hr.width * 0.75 || rc.height < hr.height * 0.75)) continue;
    const box = { x: (rc.left - hr.left) * k, y: (rc.top - hr.top) * k, w: rc.width * k, h: rc.height * k };
    const r = radiusPx(cs.borderTopLeftRadius, el.offsetWidth || box.w, el.offsetHeight || box.h);
    const painted = cs.backgroundImage !== "none" || !/rgba\(0, 0, 0, 0\)|transparent/.test(cs.backgroundColor) || cs.boxShadow !== "none" || parseFloat(cs.borderTopWidth) > 0;
    if (r > 0 || painted) return { ...box, r: Math.min(r, box.w / 2, box.h / 2), visible: true };
  }
  return { x: 0, y: 0, w: W, h: H, r: 0, visible: false };
}

function mote(far: number, anywhere: boolean): Mote {
  return {
    p: Math.random(),
    o: anywhere ? 3 + Math.random() * (far - 3) : far * (0.7 + Math.random() * 0.3),
    fall: far * (0.11 + Math.random() * 0.15),
    w: 0.6 + Math.random() * 0.9,
    trail: [],
  };
}

/** Void's stand-in for the moths: specks spiral in to the card, heat from silver to red and vanish at its edge with a flash; two hot spots circle the rim. */
export function HorizonCanvas({ n = 5, size = 1.5, pad = 24, behind = false, over = false }: MothSwarmProps) {
  const tier = usePerfTier();
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const cv = ref.current;
    const host = cv?.parentElement;
    const ctx = cv ? context2d(cv) : null;
    if (!cv || !host || !ctx) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const scale = size / 1.5;
    let W = 0;
    let H = 0;
    let B: Shape = { x: 0, y: 0, w: 0, h: 0, r: 0, visible: true };
    let last = performance.now();
    let loop: Loop | null = null;
    const rimLayer = document.createElement("canvas");
    let rimDirty = true;
    const fit = () => {
      const r = host.getBoundingClientRect();
      const w = host.offsetWidth || r.width;
      const h = host.offsetHeight || r.height;
      if (w === W && h === H) return;
      W = w;
      H = h;
      B = shapeOf(host, W, H);
      cv.width = (W + 2 * pad) * dpr;
      cv.height = (H + 2 * pad) * dpr;
      rimDirty = true;
      loop?.restart();
    };
    fit();
    const stopSize = observeSize(host, fit);
    const far = !over && H <= 64 ? Math.min(pad * 0.95, 14) : pad * 0.95;
    const count = Math.max(6, Math.ceil(n * MOTES_PER_MOTH * TIER_POINTS[tier]));
    const motes = Array.from({ length: count }, () => mote(far, true));
    let flashes: Flash[] = [];
    const at = (p: number, o: number) => {
      if (B.visible) return edgeAt(p, o, B.w, B.h, B.r, pad, B.x, B.y);
      const a = p * 2 * Math.PI;
      return { x: pad + W / 2 + Math.cos(a) * (W / 2 + o * 0.6), y: pad + H / 2 + Math.sin(a) * (H / 2 + o), nx: -Math.cos(a), ny: -Math.sin(a) };
    };
    const rim = (c: CanvasRenderingContext2D, o: number, style: string, width: number) => {
      c.strokeStyle = style;
      c.lineWidth = width;
      c.beginPath();
      for (let i = 0; i <= RIM_STEPS; i++) {
        const e = at(i / RIM_STEPS, o);
        if (i) c.lineTo(e.x, e.y);
        else c.moveTo(e.x, e.y);
      }
      c.closePath();
      c.stroke();
    };
    const paintRim = () => {
      rimDirty = false;
      rimLayer.width = cv.width;
      rimLayer.height = cv.height;
      const c = rimLayer.getContext("2d");
      if (!c || !B.visible) return;
      c.setTransform(dpr, 0, 0, dpr, 0, 0);
      c.lineJoin = "round";
      rim(c, pad * 0.11, `rgba(214,31,58,${(0.035 * RIM_PEAK).toFixed(3)})`, pad * 0.22);
      rim(c, pad * 0.055 + 1, `rgba(214,31,58,${(0.1 * RIM_PEAK).toFixed(3)})`, 6);
      rim(c, 1, `rgba(255,90,112,${(0.32 * RIM_PEAK).toFixed(3)})`, 2);
    };
    const spot = (p: number, len: number, a: number) => {
      for (let i = 0; i < SPOT_STEPS; i++) {
        const t0 = i / SPOT_STEPS;
        const t1 = (i + 1) / SPOT_STEPS;
        const env = Math.sin((Math.PI * (t0 + t1)) / 2);
        const e0 = at(p - len / 2 + len * t0, 1);
        const e1 = at(p - len / 2 + len * t1, 1);
        ctx.beginPath();
        ctx.moveTo(e0.x, e0.y);
        ctx.lineTo(e1.x, e1.y);
        ctx.strokeStyle = `rgba(255,60,90,${(0.22 * a * env).toFixed(3)})`;
        ctx.lineWidth = 5;
        ctx.stroke();
        ctx.strokeStyle = `rgba(255,226,230,${(0.85 * a * env).toFixed(3)})`;
        ctx.lineWidth = 1.2;
        ctx.stroke();
      }
    };
    loop = createLoop(
      cv,
      (t) => {
        const dt = Math.min(0.05, (t - last) / 1000);
        last = t;
        const s = t / 1000;
        const L = 2 * (B.w + B.h) - (8 - 2 * Math.PI) * B.r || 1;
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, W + 2 * pad, H + 2 * pad);
        ctx.lineJoin = "round";
        const br = 1 + 0.18 * Math.sin(s * 1.3);
        if (B.visible) {
          if (rimDirty) paintRim();
          ctx.globalAlpha = br / RIM_PEAK;
          ctx.drawImage(rimLayer, 0, 0, W + 2 * pad, H + 2 * pad);
          ctx.globalAlpha = 1;
        }
        ctx.lineCap = "butt";
        if (B.visible) {
          spot(s * 0.035, 0.1, 0.55);
          spot(s * 0.035 + 0.5, 0.06, 0.35);
        }
        flashes = flashes.filter((f) => s - f.t < 0.45);
        for (const f of flashes) spot(f.p, 0.025, 0.9 * (1 - (s - f.t) / 0.45));
        ctx.lineCap = "round";
        for (let i = 0; i < motes.length; i++) {
          const m = motes[i]!;
          const g = 1 + far / (m.o + 6);
          m.o -= m.fall * g * dt;
          m.p += ((far / 46) * (4 + 18 * (1 - m.o / far) ** 2) * g * dt) / L;
          if (m.o <= 1) {
            if (B.visible) flashes.push({ p: m.p, t: s });
            motes[i] = mote(far, false);
            continue;
          }
          const e = at(m.p, m.o);
          m.trail.push(e.x, e.y);
          if (m.trail.length > TRAIL * 2) m.trail.splice(0, 2);
          const k = 1 - m.o / far;
          const [r, gg, b] = heat(k);
          const fade = Math.min(1, (far - m.o) / (far * 0.18));
          const steps = m.trail.length / 2;
          for (let g = 0; g < TRAIL_BANDS && steps > 1; g++) {
            const j0 = 1 + Math.floor(((steps - 1) * g) / TRAIL_BANDS);
            const j1 = 1 + Math.floor(((steps - 1) * (g + 1)) / TRAIL_BANDS);
            if (j1 <= j0) continue;
            const f = (j1 - 1) / (steps - 1);
            ctx.strokeStyle = `rgba(${r | 0},${gg | 0},${b | 0},${((0.15 + 0.65 * k) * f * fade).toFixed(3)})`;
            ctx.lineWidth = m.w * (0.4 + 0.8 * f) * (1 + k * 0.6) * scale;
            ctx.beginPath();
            ctx.moveTo(m.trail[2 * j0 - 2]!, m.trail[2 * j0 - 1]!);
            for (let j = j0; j < j1; j++) ctx.lineTo(m.trail[2 * j]!, m.trail[2 * j + 1]!);
            ctx.stroke();
          }
        }
        if (tier === "lite") return false;
      },
      () => {
        last = performance.now();
      },
    );
    return () => {
      loop?.dispose();
      stopSize();
      rimLayer.width = 0;
    };
  }, [n, size, pad, over, tier]);

  return (
    <canvas
      ref={ref}
      aria-hidden="true"
      data-fx="horizon"
      style={{
        position: "absolute",
        left: -pad,
        top: -pad,
        width: `calc(100% + ${2 * pad}px)`,
        height: `calc(100% + ${2 * pad}px)`,
        pointerEvents: "none",
        zIndex: behind ? -1 : 0,
      }}
    />
  );
}
