import type { PricesSetup } from "../../bindings/PricesSetup";

export function countryName(language: string, code: string): string {
  try {
    return new Intl.DisplayNames([language], { type: "region" }).of(code) ?? code;
  } catch {
    return code;
  }
}

/** "€ Euro", or just the name where the symbol is the code itself. */
export function currencyName(language: string, code: string): string {
  try {
    const name = new Intl.DisplayNames([language], { type: "currency" }).of(code) ?? code;
    const symbol = new Intl.NumberFormat(language, { style: "currency", currency: code, currencyDisplay: "narrowSymbol" }).formatToParts(0).find((p) => p.type === "currency")?.value ?? code;
    const capital = name.charAt(0).toLocaleUpperCase(language) + name.slice(1);
    return symbol === code ? capital : `${symbol} ${capital}`;
  } catch {
    return code;
  }
}

/** Currency first, then the country prices are asked for: "€ Euro · Germany". */
export function currencyAndCountry(language: string, setup: PricesSetup, country = setup.country): string {
  const currency = setup.currencies[setup.countries.indexOf(country)];
  const place = countryName(language, country);
  return currency ? `${currencyName(language, currency)} · ${place}` : place;
}
