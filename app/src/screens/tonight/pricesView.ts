import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { DealFilter } from "../../bindings/DealFilter";
import type { DealItem } from "../../bindings/DealItem";
import type { DealsView } from "../../bindings/DealsView";
import type { WishOfferView } from "../../bindings/WishOfferView";
import { useShell } from "../../shell/context";

/** One store's offer. `title` is the store's own name for what matched, shown so a wrong edition is visible. */
export type PriceOffer = WishOfferView;

/**
 * A game you could buy now: a released wishlist game you do not own, or released DLC for a game you own. Every word and
 * every flag comes from Rust; the panel only draws them. `strength` (0 to 100) is how strongly the price shows on the theme
 * gradient, `meter` (0 to 1) where today's price sits from the lowest ever to the regular price.
 */
export type PriceItem = DealItem;
export type PriceFilter = DealFilter;
export type PriceFilterKey = "sale" | "lowest" | "all";
export type PriceState = DealsView["state"];

/** Items come sorted by biggest discount first; each filter's flag is set in Rust, so the panel never decides what is on sale. */
export type PricesView = DealsView;

const waiting: PricesView = { state: "checking", today: "", checked: "", country: "", subtitle: "", last_check: "", filters: [], items: [], itad: false, rates: false };

/** The Deals panel from `MothApi`, read again whenever the shell's data changes. Shows "checking" until the first answer. */
export function usePricesView(): PricesView & { failed?: boolean } {
  const api = useApi();
  const { revision } = useShell();
  const [view, setView] = useState<PricesView & { failed?: boolean }>(waiting);
  useEffect(() => {
    let live = true;
    api.getDeals().then(
      (v) => live && setView(v),
      () => live && setView((old) => (old === waiting || old.failed ? { ...waiting, state: "off", failed: true } : old)),
    );
    return () => {
      live = false;
    };
  }, [api, revision]);
  return view;
}

export const showsIn = (key: PriceFilterKey, item: PriceItem): boolean => (key === "sale" ? item.on_sale : key === "lowest" ? item.at_lowest : true);

export type PriceKind = "both" | "game" | "dlc";
export const kindOf = (key: PriceKind, item: PriceItem): boolean => (key === "both" ? true : key === "dlc" ? item.dlc_of !== null : item.dlc_of === null);

/** The sale chips' counts for the chosen kind, so a chip never promises rows the kind choice hides. */
export const countFor = (key: PriceFilterKey, items: PriceItem[]): number => items.filter((i) => showsIn(key, i)).length;
