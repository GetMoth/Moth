import type { CSSProperties } from "react";
import type { MothSwarmProps } from "./MothSwarm";

const NOTES = ["♪", "♫", "♪", "♬", "♫"];
const NOTE_COLOURS = ["#ff6a00", "#ff3fa4", "#ffc61a", "#13b5a8", "#ff6a00"];

/** Cassette's effect draws no canvas: the game card sits in a metal tape player built from plain elements that the theme's CSS dresses (keys, reels, VU meter, notes rising from the jack). Plan's card and the recap cover get the full player, which plays its start sequence when it mounts; a live Library cover gets a small one. Other hosts get nothing. */
export function CassetteCard({ over, pad = 0, still = false }: MothSwarmProps & { still?: boolean }) {
  if (!over) return null;
  return pad >= 40 ? <Player still={still} /> : <MiniPlayer />;
}

function Player({ still }: { still: boolean }) {
  return (
    <span aria-hidden="true" className={still ? "cs-player" : "cs-player cs-go"} data-still={still}>
      <span className="cs-glow" />
      <span className="cs-neon" />
      <span className="cs-body" />
      <span className="cs-flash" />
      <span className="cs-sheen" />
      <span className="cs-vu">
        {Array.from({ length: 9 }, (_, i) => (
          <i key={i} />
        ))}
      </span>
      <span className="cs-notes">
        {NOTES.map((n, i) => (
          <i key={i} style={{ "--o": `${(i * 0.64).toFixed(2)}s`, "--x": `${Math.round((18 + i * 9) * (i % 2 ? 1 : 0.4))}px`, "--c": NOTE_COLOURS[i] } as CSSProperties}>
            {n}
          </i>
        ))}
      </span>
      <span className="cs-keys">
        <i />
        <i />
        <i />
        <i />
        <i />
      </span>
      <span className="cs-badge" />
      <span className="cs-wheel" />
      <span className="cs-vol">VOL</span>
      <span className="cs-deck">
        <span className="cs-led" />
        <span className="cs-win">
          <span className="cs-shell" />
          <span className="cs-guide a" />
          <span className="cs-guide b" />
          <span className="cs-pack l" />
          <span className="cs-pack r" />
          <span className="cs-hub l" />
          <span className="cs-hub r" />
        </span>
        <span className="cs-jack" />
      </span>
    </span>
  );
}

function MiniPlayer() {
  return (
    <span aria-hidden="true" className="cs-mini">
      <b />
      <span>
        <i />
        <i />
      </span>
    </span>
  );
}
