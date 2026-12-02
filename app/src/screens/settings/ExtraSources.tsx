import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import type { PricesSetup } from "../../bindings/PricesSetup";
import { t, uiLang } from "../../i18n/t";
import { useShell } from "../../shell/context";
import { ArtReport } from "./ArtReport";
import { DetailRow, Rows } from "./detail";
import { currencyAndCountry } from "./priceLabels";

const optional = (on: boolean) => (on ? t("Optional · On") : t("Optional · Off"));

/** Prices & covers › Prices: the key, the currency and the shops, each opening the price settings. */
export function PricesRows() {
  const api = useApi();
  const { revision } = useShell();
  const [setup, setSetup] = useState<PricesSetup | null>(null);
  useEffect(() => {
    let live = true;
    api.getPricesSetup().then(
      (s) => live && setSetup(s),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, revision]);
  const shops = setup ? (setup.chosen.length === 0 || setup.chosen.length >= setup.shops.length ? t("All {}", setup.shops.length) : t("{} of {}", setup.chosen.length, setup.shops.length)) : "";
  return (
    <Rows id="prices" title={t("Prices")}>
      <DetailRow id="prices" label={t("IsThereAnyDeal key")} value={setup ? (setup.key_saved ? t("Saved") : t("Not added")) : ""} />
      <DetailRow id="prices" label={t("Currency")} value={setup ? currencyAndCountry(uiLang(), setup) : ""} />
      {setup && setup.shops.length > 0 && <DetailRow id="prices" label={t("Shops")} value={shops} />}
    </Rows>
  );
}

/** Prices & covers › Covers and lengths: how many games have art, and the two optional keys that fill gaps. */
export function CoversRows() {
  const api = useApi();
  const [saved, setSaved] = useState({ sgdb: false, igdb: false });
  const { revision } = useShell();
  const refresh = useCallback(() => {
    Promise.all([api.getSgdbKeySaved().catch(() => false), api.getIgdbKeySaved().catch(() => false)]).then(([sgdb, igdb]) => setSaved({ sgdb, igdb }));
  }, [api]);
  useEffect(refresh, [refresh, revision]);
  return (
    <Rows id="covers" title={t("Covers and lengths")}>
      <div className="st-row st-art">
        <span className="st-row-text">
          <span className="st-row-label">{t("Covers")}</span>
          <ArtReport />
        </span>
      </div>
      <DetailRow id="sgdb" label="SteamGridDB" sub={t("Art for games your stores and Lutris have no cover for.")} value={optional(saved.sgdb)} testId="extra-sgdb" />
      <DetailRow id="igdb" label="IGDB" sub={t("Lengths for games HowLongToBeat doesn't know.")} value={optional(saved.igdb)} testId="extra-igdb" />
    </Rows>
  );
}
