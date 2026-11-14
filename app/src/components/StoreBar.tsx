import { brandColor, storeBarLabel } from "../brand/brands";
import { cx } from "./cx";

/** One equal segment per store in the store's colour, 2px apart; drawn in the order given. */
export function StoreBar({ stores, className }: { stores: ReadonlyArray<string>; className?: string }) {
  if (stores.length === 0) return null;
  const label = storeBarLabel(stores);
  return (
    <span className={cx("m-store-bar", className)} role="img" aria-label={label} title={label}>
      {stores.map((s) => (
        <i key={s} style={{ background: brandColor(s) }} />
      ))}
    </span>
  );
}
