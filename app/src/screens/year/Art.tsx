import type { CSSProperties } from "react";
import { coverImage } from "../../components/coverImage";
import { cx } from "../../components/cx";

export type ArtProps = { appid: string; name: string; className?: string; style?: CSSProperties; onOpen?: () => void };

/** A cover-art thumbnail: a button that opens the game, or a plain span without a handler. */
export function Art({ appid, name, className, style, onOpen }: ArtProps) {
  const art = { backgroundImage: coverImage(name, appid), ...style };
  if (!onOpen) return <span className={cx("yr-art", className)} style={art} role="img" aria-label={name} />;
  return <button type="button" className={cx("yr-art", className)} style={art} aria-label={name} title={name} onClick={onOpen} />;
}
