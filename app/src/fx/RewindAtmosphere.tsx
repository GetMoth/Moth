import type { CSSProperties } from "react";
import "../styles/fx.css";
import { rewindBackground } from "./rewindChapters";
import { useReducedMotion } from "./useReducedMotion";

const ORBS = [
  { left: "-12%", top: "-18%", width: "70%", height: "75%", background: "radial-gradient(closest-side,rgba(var(--rw-amber, 255,179,71),.26),transparent)", "--dur": "14s", "--dir": "alternate" },
  { right: "-16%", bottom: "-24%", width: "78%", height: "85%", background: "radial-gradient(closest-side,rgba(var(--rw-violet, 143,107,255),.34),transparent)", "--dur": "18s", "--dir": "alternate-reverse" },
  { left: "28%", top: "36%", width: "46%", height: "46%", background: "radial-gradient(closest-side,rgba(var(--rw-pink, 231,166,216),.16),transparent)", "--dur": "22s", "--dir": "alternate" },
] as const;

/** Soft orbs drifting by `transform` alone; the gradient is rasterised once on its own layer. */
export function Aurora() {
  const still = useReducedMotion();
  return (
    <div aria-hidden="true" style={{ position: "absolute", inset: 0, overflow: "hidden", pointerEvents: "none", zIndex: -1 }}>
      {ORBS.map((o, i) => (
        <div key={i} className="fx-orb" data-still={still} style={o as CSSProperties} />
      ))}
    </div>
  );
}

/** Three rows of 10 covers (twice over) drifting at 70s, 84s and 98s. Nothing under reduced motion. */
export function CoverMarquee({ covers }: { covers: string[] }) {
  const still = useReducedMotion();
  if (still || !covers.length) return null;
  const rows = [0, 1, 2].map((r) => {
    const row = Array.from({ length: 10 }, (_, k) => covers[(r * 7 + k) % covers.length]!);
    return row.concat(row);
  });
  return (
    <div aria-hidden="true" className="fx-marquee">
      <div className="fx-marquee-tilt">
        {rows.map((row, r) => (
          <div key={r} className="fx-marquee-row" style={{ animation: `${r % 2 ? "mothMarqR" : "mothMarqL"} ${70 + r * 14}s linear infinite` }}>
            {row.map((bg, i) => (
              <span key={i} style={{ backgroundImage: bg }} />
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}

export type RewindAtmosphereProps = {
  chapter: number;
  covers?: string[];
};

/** Aurora orbs, the chapter's background and (chapter 1) the cover marquee, filling an isolated parent. */
export function RewindAtmosphere({ chapter, covers = [] }: RewindAtmosphereProps) {
  return (
    <>
      <Aurora />
      <div aria-hidden="true" style={{ position: "absolute", inset: 0, zIndex: -1, pointerEvents: "none", background: rewindBackground(chapter) }} />
      {chapter === 1 && <CoverMarquee covers={covers} />}
    </>
  );
}
