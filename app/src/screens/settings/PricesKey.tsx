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
import { ConfirmDialog } from "./ConfirmDialog";
import { countryName, currencyAndCountry } from "./priceLabels";

const ITAD_LINK = "https://isthereanydeal.com/apps/my/";

/** The Prices page: where prices come from, the optional IsThereAnyDeal key, the currency and the stores. */
export function PricesKey() {
  const api = useApi();
  const toast = useToast();
  const language = uiLang();
  const prices = usePricesView();
  const [setup, setSetup] = useState<PricesSetup | null>(null);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [keyError, setKeyError] = useState<string | null>(null);
  const [removing, setRemoving] = useState(false);
  const load = useCallback(() => {
    api.getPricesSetup().then(setSetup, (e: unknown) => toast(messageOf(e)));
  }, [api, toast]);
  useEffect(load, [load, prices.state]);
  const countries = useMemo(() => (setup ? setup.countries.map((value) => ({ value, label: currencyAndCountry(language, setup, value) })) : []), [setup, language]);

  const run = (job: Promise<PricesSetup>, done: string, failed?: (message: string) => void) => {
    setBusy(true);
    setKeyError(null);
    job
      .then(
        (next) => {
          setSetup(next);
          setKey("");
          toast(done);
        },
        (e: unknown) => {
          failed?.(messageOf(e));
          toast(messageOf(e));
        },
      )
      .finally(() => setBusy(false));
  };

  const saved = setup?.key_saved ?? false;
  const refreshLine = prices.state === "checking" ? t("Refreshing prices…") : prices.checked ? t("{}. Prices refresh once a day.", prices.checked) : t("Prices refresh once a day.");
  return (
    <div className="pk" data-testid="prices-key-field">
      <section className="pk-block">
        <h3 className="pk-head">{t("Where prices come from")}</h3>
        <p className="pk-line">{saved ? t("IsThereAnyDeal and CheapShark. CheapShark prices are in US dollars, converted to your currency.") : t("CheapShark, with no key needed. Its prices are in US dollars, converted to your currency.")}</p>
        <p className="pk-meta">{t("Wishlist game ids and titles are sent to cheapshark.com for prices. Exchange rates come from open.er-api.com.")}</p>
        {prices.state !== "error" && <p className="pk-meta">{refreshLine}</p>}
      </section>
      <section className="pk-block">
        <h3 className="pk-head">
          {t("IsThereAnyDeal key")}
          <span className="pk-tag">{saved ? t("Saved") : t("Optional")}</span>
        </h3>
        <p className="pk-line">{t("Adds full price history and your local stores.")}</p>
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
            <Button size="sm" variant="secondary" disabled={busy} onClick={() => setRemoving(true)}>
              {t("Remove key")}
            </Button>
          </div>
        ) : (
          <div className="st-keyfield-row pk-field">
            <div className="st-keyfield-input">
              <Input label={t("IsThereAnyDeal key")} placeholder={t("Paste your key")} autoComplete="off" spellCheck={false} value={key} aria-invalid={keyError ? true : undefined} aria-describedby={keyError ? "pk-key-error" : undefined} onChange={(e) => {
                setKey(e.target.value);
                setKeyError(null);
              }} />
            </div>
            <Button size="sm" variant="secondary" aria-label={t("Save key for prices")} disabled={busy || !key.trim()} onClick={() => run(api.setItadKey(key.trim()), t("Price key saved"), setKeyError)}>
              {t("Save key")}
            </Button>
          </div>
        )}
        {keyError && !saved && (
          <p className="st-note st-keyfield-error" role="alert" id="pk-key-error">
            {keyError}
          </p>
        )}
        {removing && (
          <ConfirmDialog title={t("Remove key")} confirm={t("Remove key")} onClose={() => setRemoving(false)} onConfirm={() => run(api.clearItadKey(), t("Price key removed"))}>
            <p>{t("Moth forgets this key. You can paste it again later.")}</p>
            <p>{t("Prices saved with it are deleted too.")}</p>
          </ConfirmDialog>
        )}
        <p className="pk-meta">{t("With a key, your wishlist game names go to isthereanydeal.com once a day.")}</p>
        <button type="button" className="st-link pk-link" onClick={() => void api.openLink(ITAD_LINK).catch((e: unknown) => toast(messageOf(e)))}>
          {t("Get a free key on isthereanydeal.com")}
        </button>
      </section>
      {setup && (
        <section className="pk-block">
          <h3 className="pk-head">{t("Currency")}</h3>
          <div className="pk-field">
            <Select label={t("Currency")} hint={t("From your system; change it if you buy in another store region.")} value={setup.country} onChange={(e) => run(api.setPricesCountry(e.target.value), t("Prices will use {}", countryName(language, e.target.value)))} options={countries} />
          </div>
        </section>
      )}
      {setup && setup.shops.length > 0 && (
        <section className="pk-block" data-testid="prices-shops">
          <h3 className="pk-head">{t("Stores")}</h3>
          <p className="pk-line">{t("Show prices from these stores. All are on until you turn one off.")}</p>
          <div className="pk-list">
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
        </section>
      )}
    </div>
  );
}
