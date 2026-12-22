import type { CSSProperties, ReactNode } from "react";
import type { Glow } from "../bindings/Glow";
import { MothSwarm } from "../fx/MothSwarm";
import { TvSwarm } from "../tv/swarm";
import { CoverArt } from "./CoverArt";
import type { CoverWidth } from "./coverImage";
import { cx } from "./cx";
import { LIVE_RING, glowStyle } from "./glowStyle";

export type CoverProps = {
  name: string;
  appid?: string;
  glow?: Glow;
  live?: boolean;
  hoverLift?: boolean;
  liveSwarm?: "hero" | "tile";
  /** The lit card of a TV screen: the TV swarm (frame counts), lit or not. */
  tvSwarm?: boolean;
  width?: number | string;
  /** The smaller copy to ask for (a Library tile: 480); none for the full picture, which the card header shares with its backdrop. */
  thumb?: CoverWidth;
  radius?: number | string;
  onClick?: () => void;
  className?: string;
  overlay?: ReactNode;
};

export function Cover({ name, appid, glow, live = false, hoverLift = false, liveSwarm = "tile", tvSwarm = false, width, thumb, radius, onClick, className, overlay }: CoverProps) {
  const lit = glow ? glowStyle(glow) : null;
  const ring = live ? LIVE_RING : (lit?.ring ?? "0 0 0 1px var(--color-neutral-900)");
  const pool = live ? 1 : (lit?.pool ?? 0);
  const style: CSSProperties = { boxShadow: ring, ...(radius !== undefined && { borderRadius: radius }) };
  const layer = (
    <CoverArt name={name} appid={appid} filter={live ? "none" : lit?.filter} width={thumb} />
  );
  const wrapStyle: CSSProperties | undefined = width !== undefined ? { width } : undefined;

  return (
    <span className={cx("m-cover-wrap", className)} style={wrapStyle} data-hover={hoverLift}>
      {tvSwarm ? <TvSwarm recording={live} /> : live && (liveSwarm === "hero" ? <MothSwarm pad={44} n={9} size={1.6} behind over /> : <MothSwarm pad={26} n={9} size={1.4} behind over />)}
      {pool > 0 && <span className="m-cover-pool" aria-hidden="true" data-live={live} style={{ opacity: pool }} />}
      {onClick ? (
        <button type="button" className="m-cover" aria-label={name} onClick={onClick} style={style}>
          {layer}
        </button>
      ) : (
        <span className="m-cover" role="img" aria-label={name} style={style}>
          {layer}
        </span>
      )}
      {overlay}
    </span>
  );
}
