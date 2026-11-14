import "../styles/fx.css";
import { useEffect, useRef } from "react";
import { TAU, context2d } from "./loop";
import { useReducedMotion } from "./useReducedMotion";
import { pageTheme } from "../themes";

const NOISE =
  "url(\"data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='200' height='200'><filter id='n'><feTurbulence type='fractalNoise' baseFrequency='.85' numOctaves='2' stitchTiles='stitch'/><feColorMatrix values='0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  0 0 0 1 0'/></filter><rect width='100%' height='100%' filter='url(%23n)'/></svg>\")";

/** Built but not mounted anywhere (README 6.10). */
export function FilmGrain() {
  const still = useReducedMotion();
  return <div aria-hidden="true" className="fx-grain" style={{ backgroundImage: NOISE, ...(still && { animation: "none" }) }} />;
}

/** The blurred hero backdrop behind Rewind chapter 2. Built but not mounted (README 6.10). */
export function BlurredBackdrop({ image }: { image: string }) {
  return (
    <>
      <div aria-hidden="true" style={{ position: "absolute", inset: -40, zIndex: -2, background: `center 30%/cover no-repeat ${image}`, filter: "blur(48px) saturate(1.2) brightness(.45)", transform: "scale(1.1)" }} />
      <div aria-hidden="true" style={{ position: "absolute", inset: 0, zIndex: -1, background: "linear-gradient(90deg,rgba(11,10,18,.92) 20%,rgba(11,10,18,.5) 60%,rgba(11,10,18,.75)),linear-gradient(0deg,#0b0a12,transparent 30%)" }} />
    </>
  );
}

type Dot = { x: number; y: number; vx: number; vy: number; r: number; c: string; life: number; decay: number; ph: number; fq: number; drift: number; t: number };

const pick = (list: readonly string[]) => list[(Math.random() * list.length) | 0]!;

function spawnDots(dots: Dot[], x: number, y: number, n: number, spread: number, up: boolean) {
  for (let i = 0; i < n; i++) {
    const ang = up ? -Math.PI / 2 + (Math.random() - 0.5) * 2.2 : Math.random() * TAU;
    const sp = (1.2 + Math.random() * 2.4) * spread;
    dots.push({ x, y, vx: Math.cos(ang) * sp, vy: Math.sin(ang) * sp - 0.6, r: 0.8 + Math.random() * 1.3, c: pick(pageTheme().bokeh), life: 1, decay: 0.008 + Math.random() * 0.008, ph: Math.random() * TAU, fq: 0.12 + Math.random() * 0.12, drift: (Math.random() - 0.5) * 0.06, t: 0 });
  }
}

function drawDot(ctx: CanvasRenderingContext2D, d: Dot) {
  const tw = 0.65 + 0.35 * Math.sin(d.t * 0.35 + d.ph);
  const al = Math.min(1, d.life * 2) * tw;
  const gr = d.r * 4;
  const g = ctx.createRadialGradient(d.x, d.y, 0, d.x, d.y, gr);
  g.addColorStop(0, `rgba(${d.c},${al * 0.5})`);
  g.addColorStop(1, `rgba(${d.c},0)`);
  ctx.fillStyle = g;
  ctx.beginPath();
  ctx.arc(d.x, d.y, gr, 0, TAU);
  ctx.fill();
  ctx.fillStyle = `rgba(255,244,227,${al})`;
  ctx.beginPath();
  ctx.arc(d.x, d.y, d.r, 0, TAU);
  ctx.fill();
}

function stepDot(d: Dot): boolean {
  d.t++;
  d.vx = d.vx * 0.97 + Math.cos(d.t * d.fq + d.ph) * 0.09 + d.drift;
  d.vy = d.vy * 0.97 - 0.028 + Math.sin(d.t * d.fq * 1.7 + d.ph) * 0.05;
  d.x += d.vx;
  d.y += d.vy;
  d.life -= d.decay;
  return d.life > 0 && d.y >= -20;
}

function liveAnchors(H: number): Element[] {
  return [...document.querySelectorAll('[data-moth="live-only"]')]
    .filter((el) => {
      const r = el.getBoundingClientRect();
      return r.width && r.bottom > 0 && r.top < H;
    })
    .slice(0, 3);
}

function pressedLamp(e: PointerEvent): boolean {
  const el = (e.target as Element | null)?.closest?.(".btn-primary,[data-lamp]");
  return !!el && !(el as HTMLButtonElement).disabled;
}

function startBokeh(cv: HTMLCanvasElement, ctx: CanvasRenderingContext2D) {
  let W = 0;
  let H = 0;
  let dpr = 1;
  let raf = 0;
  const dots: Dot[] = [];
  const size = () => {
    dpr = Math.min(2, window.devicePixelRatio || 1);
    W = window.innerWidth;
    H = window.innerHeight;
    cv.width = W * dpr;
    cv.height = H * dpr;
  };
  const loop = () => {
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
    ctx.globalCompositeOperation = "lighter";
    for (let k = dots.length - 1; k >= 0; k--) {
      const d = dots[k]!;
      if (stepDot(d)) drawDot(ctx, d);
      else dots.splice(k, 1);
    }
    ctx.globalCompositeOperation = "source-over";
    raf = dots.length ? requestAnimationFrame(loop) : 0;
    if (!raf) ctx.clearRect(0, 0, W, H);
  };
  const burst = (x: number, y: number, n: number, spread: number, up: boolean) => {
    spawnDots(dots, x, y, n, spread, up);
    if (!raf) raf = requestAnimationFrame(loop);
  };
  const down = (e: PointerEvent) => {
    if (pressedLamp(e)) burst(e.clientX, e.clientY, 14, 1, false);
  };
  const fireLive = () => {
    for (const el of liveAnchors(H)) {
      const r = el.getBoundingClientRect();
      burst(r.left + r.width / 2, r.top + Math.min(r.height / 2, 30), 12, 0.8, true);
    }
  };
  size();
  window.addEventListener("resize", size);
  window.addEventListener("pointerdown", down, { passive: true });
  const stop = () => {
    cancelAnimationFrame(raf);
    window.removeEventListener("resize", size);
    window.removeEventListener("pointerdown", down);
  };
  return { fireLive, stop };
}

function LightLayerCanvas({ fxKey }: { fxKey?: number | string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const api = useRef<(() => void) | null>(null);

  useEffect(() => {
    const cv = ref.current;
    const ctx = cv ? context2d(cv) : null;
    if (!cv || !ctx) return;
    const bokeh = startBokeh(cv, ctx);
    api.current = bokeh.fireLive;
    return () => {
      bokeh.stop();
      api.current = null;
    };
  }, []);

  useEffect(() => {
    if (!fxKey) return;
    const t = setTimeout(() => api.current?.(), 380);
    return () => clearTimeout(t);
  }, [fxKey]);

  return <canvas ref={ref} aria-hidden="true" style={{ position: "fixed", inset: 0, width: "100vw", height: "100vh", zIndex: 97, pointerEvents: "none" }} />;
}

/** Event-driven bokeh on primary buttons. Built but not mounted (README 6.10). */
export function LightLayer({ fxKey }: { fxKey?: number | string }) {
  const reduced = useReducedMotion();
  return reduced ? null : <LightLayerCanvas fxKey={fxKey} />;
}
