import type { DealsView } from "../bindings/DealsView";
import type { PricesSetup } from "../bindings/PricesSetup";
import type { MothApi } from "./MothApi";
import viewFixture from "./fixtures/prices/view.json";

export type WishPricesApi = Pick<MothApi, "getDeals" | "refreshDeals" | "getPricesSetup" | "setItadKey" | "clearItadKey" | "setPricesCountry" | "setPricesShops">;

const CURRENCY: Record<string, string> = { CH: "CHF", GB: "GBP", US: "USD", CA: "CAD", AU: "AUD", PL: "PLN", RS: "RSD", SE: "SEK", JP: "JPY", BR: "BRL" };
const COUNTRIES = ["DE", "AT", "CH", "FR", "ES", "IT", "NL", "GB", "US", "CA", "AU", "PL", "RS", "SE", "JP", "BR"];

/**
 * The Deals panel on fixture data. `?prices=off|checking|error` shows the other panel states, `?prices=nosale` a refresh
 * that found nothing on sale and `?prices=noted` the status line of the last refresh (as `moth_core::deals_note::line` words it).
 */
export function wishPricesFixture(search: string = globalThis.location?.search ?? ""): { api: WishPricesApi } {
  const forced = new URLSearchParams(search).get("prices");
  let keySaved = forced !== "off";
  let country = viewFixture.country;
  let chosen: string[] = [];
  const shops = ["Fanatical", "GamersGate", "Humble Store"];
  const setup = (): PricesSetup => ({ key_saved: keySaved, country, countries: COUNTRIES, currencies: COUNTRIES.map((c) => CURRENCY[c] ?? "EUR"), shops, chosen });
  const view = (): DealsView => {
    const v = { ...structuredClone(viewFixture), state: "ready" } as unknown as DealsView;
    v.country = country;
    if (!keySaved) v.state = "off";
    else if (forced === "checking" || forced === "error") v.state = forced;
    if (forced === "noted") v.last_check = "5 Dec 21:04 · 12 wishlist games, 10 found, 2 not found, 9 prices refreshed";
    if (forced === "nosale") {
      v.items = v.items.filter((i) => !i.on_sale);
      v.subtitle = "Nothing on sale";
      v.filters = [
        { key: "sale", label: "On sale", count: 0 },
        { key: "lowest", label: "At its lowest price", count: 0 },
        { key: "all", label: "All", count: v.items.length },
      ];
    }
    return v;
  };
  return {
    api: {
      getDeals: () => Promise.resolve(view()),
      refreshDeals: () => Promise.resolve(view()),
      getPricesSetup: () => Promise.resolve(setup()),
      setItadKey: (key) => {
        if (!key.trim()) return Promise.reject(new Error("That does not look like a key."));
        keySaved = true;
        return Promise.resolve(setup());
      },
      clearItadKey: () => {
        keySaved = false;
        return Promise.resolve(setup());
      },
      setPricesShops: (list) => {
        chosen = list.length === shops.length ? [] : list;
        return Promise.resolve(setup());
      },
      setPricesCountry: (code) => {
        country = code;
        return Promise.resolve(setup());
      },
    },
  };
}
