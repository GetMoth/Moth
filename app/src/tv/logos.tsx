import { orderStores } from "../brand/brands";
import { BrandLogo } from "../components/BrandLogo";
import { TV_LOGO } from "./logoSizes";

type TvBrandProps = { id: string; kind: keyof typeof TV_LOGO; color?: string; label?: string; className?: string };

export function TvBrand({ id, kind, color, label, className }: TvBrandProps) {
  const { tile, size } = TV_LOGO[kind];
  return <BrandLogo id={id} tile={tile} size={size} tint={kind === "signIn" ? 18 : 16} color={color} label={label} className={className} />;
}

/** The Library header's stores: a mark each, in the logo order, with the sentence for assistive tech. */
export function TvStoreMarks({ stores, label }: { stores: ReadonlyArray<string>; label: string }) {
  if (stores.length === 0) return null;
  return (
    <span className="lbtv-stores" role="group" aria-label={label}>
      {orderStores(stores).map((s) => (
        <TvBrand key={s} id={s} kind="header" label={s} />
      ))}
    </span>
  );
}
