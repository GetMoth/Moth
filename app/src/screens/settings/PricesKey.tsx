import { useCallback, useEffect, useMemo, useState } from "react";
import { useApi } from "../../api";
import type { PricesSetup } from "../../bindings/PricesSetup";
import { Button } from "../../components/Button";
import { Input, Select } from "../../components/Input";
import { Switch } from "../../components/Switch";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { t, uiLang } from "../../i18n/t";
import { usePricesView } from "../tonight/pricesView";
import { countryName, currencyAndCountry } from "./priceLabels";

const ITAD_LINK = "https://isthereanydeal.com/apps/my/";

/** The IsThereAnyDeal key: wishlist prices stay off, and nothing is sent, until a key is saved. Laid out like `IgdbKey`. */
export function PricesKey() {
  const api = useApi();
  const toast = useToast();
  const language = uiLang();
  const prices = usePricesView();
  const [setup, setSetup] = useState<PricesSetup | null>(null);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const load = useCallback(() => {
    api.getPricesSetup().then(setSetup, (e: unknown) => toast(messageOf(e)));
  }, [api, toast]);
  useEffect(load, [load, prices.state]);
  const countries = useMemo(() => (setup ? setup.countries.map((value) => ({ value, label: currencyAndCountry(language, setup, value) })) : []), [setup, language]);

  const run = (job: Promise<PricesSetup>, done: string) => {
    setBusy(true);
    job
      .then(
        (next) => {
          setSetup(next);
          setKey("");
          toast(done);
        },
        (e: unknown) => toast(messageOf(e)),
      )
      .finally(() => setBusy(false));
  };

  const saved = setup?.key_saved ?? false;
  return (
    <div className="st-keyfield" data-testid="prices-key-field">
      <p className="st-note">{t("Prices (optional) shows what your released wishlist games cost in every store, and whether that is their lowest price ever. With a free IsThereAnyDeal key, your wishlist game names go to isthereanydeal.com once a day. Without it, nothing is sent.")}</p>
      {saved && prices.state === "error" && (
        <p className="st-note st-keyfield-error" role="alert">
          {t("IsThereAnyDeal didn't accept this key. Remove it, then paste a new one.")}
        </p>
      )}
      {!saved && (
        <ol className="st-note st-keyfield-steps" data-testid="prices-key-steps">
          <li>{t("Sign in or sign up on isthereanydeal.com. It is free.")}</li>
          <li>{t("Register an app there and copy its API key.")}</li>
          <li>{t("Paste the key below. Moth tests it right away.")}</li>
        </ol>
      )}
      {saved ? (
        <div className="st-keyfield-row">
          <span data-row="prices-saved">{prices.state === "error" ? t("Price key saved, not working") : t("Price key saved")}</span>
          <Button size="sm" variant="secondary" disabled={busy} onClick={() => run(api.clearItadKey(), t("Price key removed"))}>
            {t("Remove key")}
          </Button>
        </div>
      ) : (
        <div className="st-keyfield-row">
          <div className="st-keyfield-input">
            <Input label={t("IsThereAnyDeal key")} placeholder={t("Paste your key")} autoComplete="off" spellCheck={false} value={key} onChange={(e) => setKey(e.target.value)} />
          </div>
          <Button size="sm" variant="secondary" aria-label={t("Save key for prices")} disabled={busy || !key.trim()} onClick={() => run(api.setItadKey(key.trim()), t("Price key saved"))}>
            {t("Save key")}
          </Button>
        </div>
      )}
      {setup && (
        <div className="st-keyfield-country">
          <Select label={t("Currency")} hint={t("From your system; change it if you buy in another store region.")} value={setup.country} onChange={(e) => run(api.setPricesCountry(e.target.value), t("Prices will use {}", countryName(language, e.target.value)))} options={countries} />
        </div>
      )}
      {setup && setup.shops.length > 0 && (
        <div className="st-keyfield-shops" data-testid="prices-shops">
          <p className="st-note">{t("Show prices from these stores. All are on until you turn one off.")}</p>
          {setup.shops.map((shop) => {
            const on = setup.chosen.length === 0 || setup.chosen.includes(shop);
            const pick = (next: boolean) => {
              const base = setup.chosen.length === 0 ? setup.shops : setup.chosen;
              const list = next ? [...base, shop] : base.filter((x) => x !== shop);
              if (list.length === 0) return toast(t("Keep at least one store on."));
              run(api.setPricesShops(list), t("Prices will show for the stores you picked"));
            };
            return (
              <div className="st-row" key={shop}>
                <span className="st-row-label">{shop}</span>
                <Switch label={shop} checked={on} disabled={busy} onChange={pick} />
              </div>
            );
          })}
        </div>
      )}
      {saved && prices.state !== "error" && <p className="st-keyfield-tag">{prices.state === "checking" ? t("Refreshing prices…") : prices.checked ? t("{}. Prices refresh once a day.", prices.checked) : t("Prices refresh once a day.")}</p>}
      <div className="st-keyfield-links">
        <button type="button" className="st-link" onClick={() => void api.openLink(ITAD_LINK).catch((e: unknown) => toast(messageOf(e)))}>
          {t("Get a free key on isthereanydeal.com")}
        </button>
      </div>
    </div>
  );
}
