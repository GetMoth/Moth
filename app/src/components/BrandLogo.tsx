import type { CSSProperties } from "react";
import { BEFORE_MOTH_BACKGROUND, brandInitial, brandOf, logoUrl, brandColor } from "../brand/brands";
import { cx } from "./cx";

export type BrandLogoProps = {
  id: string;
  /** Logo edge in px, or a CSS length such as "1em" to follow the text around it. */
  size?: number | string;
  /** Edge of a tinted tile behind the logo; without it the logo stands alone. */
  tile?: number | string;
  /** Tint of the tile as a percentage of the brand colour. */
  tint?: number;
  /** Overrides the brand colour (grey for a store that is not connected). */
  color?: string;
  /** Names the mark for assistive tech; decorative when omitted. */
  label?: string;
  className?: string;
};

type Vars = CSSProperties & Record<`--${string}`, string>;

function Mark({ id, size, color, label }: { id: string; size: number | string; color: string; label?: string }) {
  const brand = brandOf(id);
  const a11y = label ? ({ role: "img", "aria-label": label } as const) : ({ "aria-hidden": true } as const);
  if (brand.id === "before_moth") return <span className="m-brand-swatch" data-brand={brand.id} style={{ width: size, height: size, background: BEFORE_MOTH_BACKGROUND }} {...a11y} />;
  if (brand.logo) {
    const style: Vars = { width: size, height: size, "--brand-c": color, "--brand-url": `url("${logoUrl(brand.logo)}")` };
    return <span className="m-brand-logo" data-brand={brand.id} style={style} {...a11y} />;
  }
  return (
    <span className="m-brand-initial" data-brand={brand.id} style={{ width: size, height: size, fontSize: typeof size === "number" ? Math.round(size * 0.85) : size, color }} {...a11y}>
      {brandInitial(id)}
    </span>
  );
}

/** A device or store mark: the bundled SVG drawn as a mask in the brand colour, optionally on a tinted tile; stores without a mark show their initial. */
export function BrandLogo({ id, size = 16, tile, tint = 15, color, label, className }: BrandLogoProps) {
  const c = color ?? brandColor(id);
  const mark = <Mark id={id} size={size} color={c} label={label} />;
  if (!tile) return className ? <span className={cx("m-brand", className)}>{mark}</span> : mark;
  const style: Vars = { width: tile, height: tile, borderRadius: typeof tile === "number" ? Math.round(tile * 0.3) : `calc(${tile} * 0.3)`, background: `color-mix(in srgb, ${c} ${tint}%, transparent)` };
  return (
    <span className={cx("m-brand-tile", className)} data-brand={brandOf(id).id} style={style}>
      {mark}
    </span>
  );
}
