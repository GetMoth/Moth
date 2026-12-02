import { useEffect, useState } from "react";

const KEY = "moth.frameMeter";

function stored(): boolean {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

function store(on: boolean) {
  try {
    if (on) localStorage.setItem(KEY, "1");
    else localStorage.removeItem(KEY);
  } catch {
    return;
  }
}

type Reading = { fps: number; slow: number; p95: number };

export function FrameMeter() {
  const [on, setOn] = useState(() => stored() || (typeof location !== "undefined" && new URLSearchParams(location.search).has("fps")));
  const [r, setR] = useState<Reading | null>(null);

  useEffect(() => {
    const toggle = () =>
      setOn((v) => {
        store(!v);
        return !v;
      });
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.altKey && e.key.toLowerCase() === "f") toggle();
    };
    const onTouch = (e: TouchEvent) => {
      if (e.touches.length === 3) toggle();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("touchstart", onTouch, { passive: true });
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("touchstart", onTouch);
    };
  }, []);

  useEffect(() => {
    if (!on) return;
    let raf = 0;
    let last = performance.now();
    let from = last;
    let gaps: number[] = [];
    const tick = (t: number) => {
      gaps.push(t - last);
      last = t;
      if (t - from >= 1000) {
        const sorted = gaps.slice().sort((a, b) => a - b);
        setR({ fps: Math.round((gaps.length * 1000) / (t - from)), slow: gaps.filter((g) => g > 25).length, p95: sorted[Math.floor(sorted.length * 0.95)] ?? 0 });
        gaps = [];
        from = t;
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [on]);

  if (!on) return null;
  return (
    <div
      aria-hidden="true"
      data-frame-meter=""
      style={{ position: "fixed", insetInlineStart: 8, bottom: 8, zIndex: 2147483647, padding: "4px 8px", borderRadius: 6, background: "rgb(0 0 0 / 0.72)", color: "#fff", font: "500 12px/1.3 var(--font-mono, monospace)", pointerEvents: "none", whiteSpace: "nowrap" }}
    >
      {r ? `${r.fps} fps · ${r.slow} slow · p95 ${r.p95.toFixed(1)} ms` : "…"}
    </div>
  );
}
