import { useEffect, useRef } from "react";

/** The month card's three sine waves, routed through the gaps between the stats: each stat's text cuts a hole in the waves' mask, so a wave never runs under a label. */
export function StatWaves() {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const waves = ref.current;
    const card = waves?.parentElement;
    if (!waves || !card) return;
    const measure = () => {
      const wr = waves.getBoundingClientRect();
      if (!wr.width) return;
      const holes: Array<[number, number]> = [];
      for (const stat of card.querySelectorAll(".yr-card-stat")) {
        const sr = stat.getBoundingClientRect();
        if (sr.bottom <= wr.top || sr.top >= wr.bottom) continue;
        let l = Infinity;
        let r = -Infinity;
        const walk = document.createTreeWalker(stat, NodeFilter.SHOW_TEXT);
        for (let n = walk.nextNode(); n; n = walk.nextNode()) {
          if (!n.textContent?.trim()) continue;
          const range = document.createRange();
          range.selectNodeContents(n);
          const q = range.getBoundingClientRect();
          if (q.width) {
            l = Math.min(l, q.left);
            r = Math.max(r, q.right);
          }
        }
        if (Number.isFinite(l)) holes.push([((l - wr.left - 14) / wr.width) * 100, ((r - wr.left + 14) / wr.width) * 100]);
      }
      const cut = holes.map(([a, b]) => `#000 ${Math.max(0, a - 7).toFixed(1)}%, transparent ${a.toFixed(1)}%, transparent ${b.toFixed(1)}%, #000 ${(b + 4).toFixed(1)}%`).join(", ");
      const mask = `${cut ? `linear-gradient(90deg, ${cut})` : "linear-gradient(#000, #000)"}, linear-gradient(90deg, transparent, #000 6%, #000 94%, transparent)`;
      if (waves.dataset.mask === mask) return;
      waves.dataset.mask = mask;
      waves.style.setProperty("-webkit-mask-image", mask);
      waves.style.setProperty("mask-image", mask);
      waves.style.setProperty("-webkit-mask-composite", "source-in");
      waves.style.setProperty("mask-composite", "intersect");
    };
    measure();
    const resize = new ResizeObserver(measure);
    resize.observe(card);
    const changes = new MutationObserver(measure);
    changes.observe(card, { childList: true, subtree: true, characterData: true });
    void document.fonts?.ready.then(measure);
    return () => {
      resize.disconnect();
      changes.disconnect();
    };
  }, []);
  return <div ref={ref} aria-hidden="true" className="osc-waves" />;
}
