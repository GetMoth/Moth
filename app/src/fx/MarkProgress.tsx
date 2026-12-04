import { useEffect, useRef } from "react";
import { MKP } from "../brand/mark";
import { useMarkPalette } from "./glow";
import { usePerfTier, usePowerSaving } from "./perf";
import { useReducedMotion } from "./useReducedMotion";

const VW = 961;
const VH = 933;
const BASE = 0.24;
const STILL_T = 1.2;
type Dot = { x: number; y: number; f: number; b: boolean; ph: number };
type Moth = { a: number; r: number; s: number; w: number };

function dotsOf(size: number, W: number): { dots: Dot[]; moths: Moth[]; R: number } {
  const o = document.createElement("canvas").getContext("2d");
  if (!o) return { dots: [], moths: [], R: 1 };
  const pH = new Path2D(MKP.head);
  const pW = new Path2D(MKP.wings);
  const pB = new Path2D(MKP.btns);
  const sc = size / VW;
  const ox = (W - size) / 2;
  const oy = (W - VH * sc) / 2;
  const gap = Math.max(3.2, size / 26);
  const step = gap / sc;
  const rh = step * 0.866;
  const dots: Dot[] = [];
  let row = 0;
  for (let y = rh / 2; y < VH; y += rh, row++)
    for (let x = (row % 2 ? step / 2 : 0) + step / 4; x < VW; x += step) {
      const b = o.isPointInPath(pB, x, y);
      if (!b && !o.isPointInPath(pH, x, y) && !o.isPointInPath(pW, x, y, "evenodd")) continue;
      dots.push({ x: ox + x * sc, y: oy + y * sc, f: y / VH, b, ph: ((x * 7 + y * 13) % 900) / 100 });
    }
  const moths = Array.from({ length: 5 }, (_, i) => ({ a: (i / 5) * Math.PI * 2, r: size * (0.62 + ((i * 37) % 17) / 100), s: 0.35 + ((i * 23) % 31) / 100, w: i * 1.7 }));
  return { dots, moths, R: Math.max(1, gap * 0.36) };
}

export type MarkProgressProps = {
  value?: number;
  size?: number;
  dim?: boolean;
  label: string;
  /** What the running work has done, in words: the mark is then a progressbar with this as its value text (and `value` as its share). */
  progress?: string;
};

export function MarkProgress({ value, size = 96, dim = false, label, progress }: MarkProgressProps) {
  const ref = useRef<HTMLCanvasElement>(null);
  const reduced = useReducedMotion();
  const tier = usePerfTier();
  const saving = usePowerSaving();
  const still = reduced || tier === "lite" || saving;
  const pal = useMarkPalette();
  const v = useRef(value);
  useEffect(() => {
    v.current = value;
  });
  const W = size * 1.6;
  const redraw = still ? (value ?? -1) : null;
  useEffect(() => {
    const c = ref.current;
    const g = c?.getContext("2d");
    if (!c || !g) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    c.width = W * dpr;
    c.height = W * dpr;
    g.scale(dpr, dpr);
    const { dots, moths, R } = dotsOf(size, W);
    let raf = 0;
    const t0 = performance.now();
    const frame = (now: number) => {
      const t = still ? STILL_T : (now - t0) / 1000;
      g.clearRect(0, 0, W, W);
      const val = v.current;
      const band = 1.15 - ((t * 0.32) % 1.5);
      for (const d of dots) {
        const col = d.b ? pal.btn : pal.colour(d.f);
        const lit = dim ? 0 : val !== undefined ? (d.f >= 1 - val ? 1 : 0) : Math.exp(-(((d.f - band) / 0.2) ** 2));
        const tw = still ? 1 : 0.85 + 0.15 * Math.sin(t * 2.2 + d.ph);
        const a = BASE + lit * 0.76 * tw;
        if (lit > 0.35) {
          const gr = g.createRadialGradient(d.x, d.y, 0, d.x, d.y, R * 3.2);
          gr.addColorStop(0, `rgba(${col.join(",")},${0.32 * lit})`);
          gr.addColorStop(1, `rgba(${col.join(",")},0)`);
          g.fillStyle = gr;
          g.fillRect(d.x - R * 3.2, d.y - R * 3.2, R * 6.4, R * 6.4);
        }
        g.fillStyle = dim ? `rgba(150,150,170,${a + 0.12})` : `rgba(${col.join(",")},${a})`;
        g.beginPath();
        g.arc(d.x, d.y, R, 0, Math.PI * 2);
        g.fill();
      }
      if (!dim) {
        const col = pal.colour(0.2).join(",");
        for (const m of moths) {
          const ang = m.a + t * m.s;
          g.fillStyle = `rgba(${col},0.85)`;
          g.beginPath();
          g.arc(W / 2 + Math.cos(ang) * m.r + Math.sin(t * 3 + m.w) * 3, W / 2 + Math.sin(ang) * m.r * 0.8 + Math.cos(t * 2.4 + m.w) * 3, R * 0.9, 0, Math.PI * 2);
          g.fill();
        }
      }
      if (!still) raf = requestAnimationFrame(frame);
    };
    if (still) frame(t0);
    else raf = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(raf);
  }, [size, W, dim, still, pal, redraw]);
  const bar = progress === undefined ? { role: "img" } : { role: "progressbar", "aria-valuetext": progress, "aria-valuemin": 0, "aria-valuemax": 100, "aria-valuenow": value === undefined ? undefined : Math.round(value * 100) };
  return <canvas ref={ref} {...bar} aria-label={label} className="mk-prog" data-still={still || undefined} style={{ width: W, height: W }} />;
}
