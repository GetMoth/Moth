import { Button } from "../../components/Button";
import { t } from "../../i18n/t";
import { useShell } from "../../shell/context";
import { wantSection } from "../settings/target";
import "../../styles/tonight.css";
import { KeyRefused, PriceDetail } from "../tonight/Prices";
import type { DealsView } from "../../bindings/DealsView";

/**
 * A wishlist game's price on its card: the same story the Deals panel tells, under the stats. Only while the game is on the
 * wishlist and out; once you own it the card is a normal card again. `view` is the card's own `price` from Rust.
 */
export function CardPrice({ view }: { view: DealsView }) {
  const shell = useShell();
  const item = view.items[0];
  if (view.state === "off" || (view.state === "error" && !item)) {
    const go = () => {
      wantSection("prices");
      shell.go("settings", { tab: "prices" });
    };
    return (
      <section className="cd-sec cd-price" aria-label={t("Price")}>
        <div className="cd-price-off">
          <span>{view.state === "error" ? t("IsThereAnyDeal didn't accept your price key.") : t("Prices are off.")}</span>
          <Button variant="ghost" onClick={go}>
            {view.state === "error" ? t("Fix the key") : t("Turn on prices")}
          </Button>
        </div>
      </section>
    );
  }
  if (!item) return null;
  return (
    <section className="cd-sec cd-price" aria-label={t("Price")}>
      <span className="cd-label">{t("Price")}</span>
      {view.state === "error" && <KeyRefused />}
      <div className="tn-wish" data-narrow="">
        <div className="tn-wish-inline">
          <PriceDetail item={item} view={view} onOpen={() => {}} />
        </div>
      </div>
    </section>
  );
}
