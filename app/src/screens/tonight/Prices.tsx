import { useState, type ReactNode } from "react";
import { useApi } from "../../api";
import { Button } from "../../components/Button";
import { coverImage, useCoverUrlsVersion } from "../../components/coverImage";
import { Icon } from "../../components/Icon";
import { usePanel } from "../../components/panelContext";
import { PanelBar, PanelHead } from "../../components/PanelParts";
import { t } from "../../i18n/t";
import { messageOf } from "../../api/errors";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { wantSection } from "../settings/target";
import { PriceChart, PriceMeter } from "./PriceChart";
import { countFor, kindOf, showsIn, usePricesView, type PriceFilterKey, type PriceKind, type PriceItem, type PriceOffer, type PricesView } from "./pricesView";
import { strengthStyle } from "./wishMath";

const ITAD_SITE = "https://isthereanydeal.com/";
const CHEAPSHARK_SITE = "https://www.cheapshark.com";
const RATES_SITE = "https://www.exchangerate-api.com";

function useOpenLink() {
  const api = useApi();
  const toast = useToast();
  return (url: string) => void api.openLink(url).catch((e: unknown) => toast(messageOf(e)));
}

function CreditLink({ href, children }: { href: string; children: ReactNode }) {
  const openLink = useOpenLink();
  return (
    <button type="button" className="tn-wish-credit" onClick={() => openLink(href)}>
      {children}
    </button>
  );
}

/** The credits wherever prices show: each source by name (brands, not translated), and the exchange rates when a price was converted. */
export function Credit({ itad = true, rates = false }: { itad?: boolean; rates?: boolean }) {
  return (
    <>
      {itad && <CreditLink href={ITAD_SITE}>{t("Prices by {}", "IsThereAnyDeal")}</CreditLink>}
      {itad && " \u00b7 "}
      <CreditLink href={CHEAPSHARK_SITE}>{t("Prices by {}", "CheapShark")}</CreditLink>
      {rates && " \u00b7 "}
      {rates && <CreditLink href={RATES_SITE}>{t("Rates by {}", "ExchangeRate-API")}</CreditLink>}
    </>
  );
}

/** A price: a converted CheapShark price reads "about"; one with no rate stays in US dollars and says so. */
function Price({ text, approx, usd }: { text: string; approx: boolean; usd: boolean }) {
  if (approx) return <AboutPrice text={text} />;
  if (usd) {
    return (
      <>
        {text}
        <span className="tn-usd" title={t("In US dollars: no exchange rate today")}>
          USD
        </span>
      </>
    );
  }
  return <>{text}</>;
}

/** "about {}" with the price in the slot, so a language can put the word where it belongs; only the word is muted. */
function AboutPrice({ text }: { text: string }) {
  const marker = "\u0000";
  const [before, after] = t("about {}", marker).split(marker);
  return (
    <>
      {before && <span className="tn-approx">{before}</span>}
      {text}
      {after && <span className="tn-approx tn-approx-after">{after}</span>}
    </>
  );
}

/** The discount badge: the theme gradient for a real deal, quiet for a small one. */
function Cut({ text, strength, big = false }: { text: string; strength: number; big?: boolean }) {
  if (!text) return null;
  return (
    <span className="tn-wish-cut" data-size={big ? "big" : undefined} data-weak={strength < 35 ? "" : undefined}>
      {text}
    </span>
  );
}

/** A game in the list: picks it for the price story. Real deals also say so under the price. */
function PriceRow({ item, on, onPick }: { item: PriceItem; on: boolean; onPick: () => void }) {
  return (
    <button type="button" className="tn-wish-game" aria-current={on ? "true" : undefined} aria-expanded={on} onClick={onPick}>
      <span className="tn-wish-game-cover" style={{ backgroundImage: coverImage(item.name, item.appid) }} />
      <span className="tn-wish-game-text">
        <span className="tn-radar-name">{item.name}</span>
        <span className="tn-wish-game-when">{item.dlc_of ? t("DLC for {}", item.dlc_of.name) : t("at {}", item.shop)}</span>
      </span>
      <Cut text={item.cut} strength={item.strength} />
      <span className="tn-wish-game-pricebox">
        <span className="tn-wish-game-price tn-deal" style={strengthStyle(item.strength)}>
          <Price text={item.cheapest} approx={item.approx} usd={item.usd} />
        </span>
        {item.strength >= 50 ? (
          <span className="tn-wish-game-verdict tn-deal" style={strengthStyle(item.strength)}>
            {item.verdict}
          </span>
        ) : null}
      </span>
    </button>
  );
}

/** One store's price. The matched title is always there so a wrong edition is visible; a title equal to the cheapest match is muted. */
function OfferRow({ offer: o, first }: { offer: PriceOffer; first: string }) {
  const openLink = useOpenLink();
  return (
    <button type="button" className="tn-wish-offer" data-same={o.title === first ? "" : undefined} onClick={() => openLink(o.url)} aria-label={t("{} at {}, {}", o.title, o.shop, o.approx ? t("about {}", o.price) : o.price)}>
      <span className="tn-wish-offer-shop">{o.shop}</span>
      <span className="tn-wish-offer-title">{o.title}</span>
      <span className="tn-wish-offer-cut">
        <Cut text={o.cut} strength={o.strength} />
      </span>
      <span className="tn-wish-offer-price tn-deal" style={strengthStyle(o.strength)}>
        <Price text={o.price} approx={o.approx} usd={o.usd} />
      </span>
      <Icon name="arrow-square-out" size={14} />
    </button>
  );
}

/** The three cheapest stores, the rest one tap away. */
function TopStores({ item }: { item: PriceItem }) {
  const [all, setAll] = useState(false);
  const offers = item.offers;
  const shown = all ? offers : offers.slice(0, 3);
  return (
    <>
      <ul className="tn-wish-offers-list" aria-label={t("Prices in every store")}>
        {shown.map((o) => (
          <li key={o.shop}>
            <OfferRow offer={o} first={offers[0]?.title ?? ""} />
          </li>
        ))}
      </ul>
      {offers.length > 3 && (
        <button type="button" className="tn-wish-more" aria-expanded={all} onClick={() => setAll((a) => !a)}>
          {all ? t("Fewer stores") : t("{} more stores", offers.length - 3)}
        </button>
      )}
    </>
  );
}

/**
 * The picked game: a verdict ("Good price"), today's price with its discount and a link to the cheapest store, the meter from
 * lowest ever to regular, how often it goes on sale, a year of prices, and the stores.
 */
export function PriceDetail({ item, view, onOpen }: { item: PriceItem; view: Pick<PricesView, "today" | "checked" | "itad" | "rates">; onOpen: () => void }) {
  useCoverUrlsVersion();
  const openLink = useOpenLink();
  return (
    <div className="tn-wish-detail" aria-live="polite">
      <div className="tn-wish-verdict" style={strengthStyle(item.strength)}>
        <button type="button" className="tn-radar-cover tn-wish-verdict-cover" aria-label={t("Open {}", item.dlc_of?.name ?? item.name)} onClick={onOpen}>
          <span style={{ backgroundImage: coverImage(item.name, item.appid) }} />
        </button>
        <div className="tn-wish-verdict-text">
          <span className="tn-wish-verdict-name">{item.name}</span>
          {item.dlc_of ? <span className="tn-radar-dlc">{t("DLC for {}", item.dlc_of.name)}</span> : null}
          <span className="tn-wish-verdict-word">{item.verdict}</span>
          <span className="tn-wish-verdict-line">{item.verdict_line}</span>
        </div>
        <div className="tn-wish-now-block">
          <span className="tn-wish-big tn-deal" style={strengthStyle(item.strength)}>
            <Price text={item.cheapest} approx={item.approx} usd={item.usd} />
          </span>
          <span className="tn-wish-shop">
            <Cut text={item.cut} strength={item.strength} big />
            <button type="button" className="tn-wish-go" onClick={() => openLink(item.url)}>
              {t("at {}", item.shop)}
              <Icon name="arrow-square-out" size={13} />
            </button>
          </span>
        </div>
      </div>
      <PriceMeter item={item} />
      <p className="tn-wish-verdict-line tn-wish-verdict-sub">{item.sale_story}</p>
      <PriceChart item={item} today={view.today} />
      <TopStores item={item} />
      <p className="tn-wish-checked">
        {view.checked} · <Credit itad={view.itad} rates={view.rates} />
      </p>
    </div>
  );
}

/** No prices to show yet: what the panel needs, with the one button that gets it. */
export function Setup({ state }: { state: "off" | "error" }) {
  const shell = useShell();
  const go = () => {
    wantSection("prices");
    shell.go("settings", { tab: "prices" });
  };
  return (
    <div className="tn-price-empty" data-state={state}>
      <Icon name={state === "error" ? "warning-circle" : "tag"} size={22} />
      <p className="tn-price-empty-head">{state === "error" ? t("IsThereAnyDeal didn't accept your price key.") : t("Prices are off.")}</p>
      <p className="tn-price-empty-line">
        {state === "error"
          ? t("Fix the key in Settings. Until then, prices don't refresh.")
          : t("With a free IsThereAnyDeal key, the wishlist games and DLC you could buy show here, biggest discount first.")}
      </p>
      <Button variant="secondary" onClick={go}>
        {state === "error" ? t("Fix the key") : t("Turn on prices")}
      </Button>
      <p className="tn-wish-checked">
        <Credit />
      </p>
    </div>
  );
}

export function KeyRefused() {
  const shell = useShell();
  const go = () => {
    wantSection("prices");
    shell.go("settings", { tab: "prices" });
  };
  return (
    <div className="tn-price-refused" role="alert">
      <span>{t("IsThereAnyDeal didn't accept your price key.")}</span>
      <Button variant="ghost" onClick={go}>
        {t("Fix the key")}
      </Button>
    </div>
  );
}

/** The first check is running: rows in the shape they will take, so the panel does not jump when prices land. */
function Checking() {
  return (
    <div className="tn-price-checking" aria-busy="true">
      <ul className="tn-wish-games" aria-label={t("Refreshing prices…")}>
        {[0, 1, 2, 3, 4].map((i) => (
          <li key={i} className="tn-price-ghost" />
        ))}
      </ul>
      <p className="tn-price-empty-line">{t("Refreshing prices…")}</p>
    </div>
  );
}

/**
 * Prices: only what you could buy right now, released wishlist games you do not own and released DLC for games you own,
 * biggest discount first. Games on the left, the picked one's price story on the right; on a narrow panel or the phone the
 * story opens under the tapped game.
 */
export function Prices({ onOpen, onWishlist, wishlistEmpty = false }: { onOpen: (appid: string) => void; onWishlist?: () => void; wishlistEmpty?: boolean }) {
  const panel = usePanel("tn_deals", "l");
  const view = usePricesView();
  const api = useApi();
  const { bumpRevision } = useShell();
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const refresh = () => {
    setBusy(true);
    api
      .refreshDeals()
      .catch((e: unknown) => toast(messageOf(e)))
      .finally(() => {
        setBusy(false);
        bumpRevision();
      });
  };
  const shell = useShell();
  const chooseStores = () => {
    wantSection("prices");
    shell.go("settings", { tab: "prices" });
  };
  const [filter, setFilter] = useState<PriceFilterKey>("sale");
  const [kind, setKind] = useState<PriceKind>("both");
  const [chosen, setChosen] = useState<string | null>(null);
  const ofKind = view.items.filter((i) => kindOf(kind, i));
  const items = ofKind.filter((i) => showsIn(filter, i));
  const shown = items.find((i) => i.appid === chosen) ?? null;
  const open = (i: PriceItem) => onOpen(i.dlc_of?.appid ?? i.appid);
  const detail = (i: PriceItem) => <PriceDetail item={i} view={view} onOpen={() => open(i)} />;
  const refused = view.state === "error" && view.items.length > 0;
  const listed = view.state === "ready" || refused;
  return (
    <section aria-label={t("Deals")} className="tn-section pn tn-prices" {...panel?.props}>
      <PanelHead panel={panel} title={t("Deals")} />
      <PanelBar
        actions={
          listed ? (
            <div className="tn-price-filters" role="group" aria-label={t("Show")}>
              {view.items.length > 0 &&
                view.filters.map((f) => (
                  <Button key={f.key} variant={filter === f.key ? "secondary" : "ghost"} aria-pressed={filter === f.key} onClick={() => setFilter(f.key as PriceFilterKey)}>
                    {f.label}
                    <span className="tn-price-count">{countFor(f.key as PriceFilterKey, ofKind)}</span>
                  </Button>
                ))}
              {view.items.length > 0 &&
                (
                  [
                    ["both", t("Games and DLC")],
                    ["game", t("Games")],
                    ["dlc", t("DLC")],
                  ] as const
                ).map(([k, label]) => (
                  <Button key={k} variant={kind === k ? "secondary" : "ghost"} aria-pressed={kind === k} onClick={() => setKind(k)}>
                    {label}
                  </Button>
                ))}
              <Button variant="ghost" className="tn-price-icon" iconOnly icon="arrow-clockwise" aria-label={busy ? t("Refreshing prices…") : t("Refresh prices")} title={busy ? t("Refreshing prices…") : t("Refresh prices")} data-busy={busy ? "" : undefined} disabled={busy} onClick={refresh} />
              <Button variant="ghost" className="tn-price-icon" iconOnly icon="funnel" aria-label={t("Choose stores")} title={t("Choose stores")} onClick={chooseStores} />
            </div>
          ) : null
        }
      >
        <span>{listed ? (view.items.length ? view.subtitle : t("Nothing to buy yet.")) : view.state === "checking" ? t("Refreshing prices…") : t("Wishlist games and DLC you could buy now.")}</span>
      </PanelBar>
      {refused && <KeyRefused />}
      {view.failed ? (
        <div className="tn-price-empty" role="alert">
          <Icon name="warning-circle" size={22} />
          <p className="tn-price-empty-head">{t("Prices couldn't load.")}</p>
          <Button variant="secondary" onClick={bumpRevision}>
            {t("Try again")}
          </Button>
        </div>
      ) : view.state === "off" || (view.state === "error" && !refused) ? (
        <Setup state={view.state} />
      ) : view.state === "checking" ? (
        <Checking />
      ) : !view.items.length ? (
        <div className="tn-price-empty">
          <Icon name="tag" size={22} />
          <p className="tn-price-empty-head">{wishlistEmpty ? t("Your wishlist is empty, so there is nothing to price yet.") : t("Nothing on your wishlist is out yet.")}</p>
          <p className="tn-price-empty-line">{t("Wishlist games and DLC for your games show here once they are out, with their price in every store.")}</p>
          {onWishlist && (
            <Button variant="secondary" onClick={onWishlist}>
              {t("Open wishlist")}
            </Button>
          )}
        </div>
      ) : !items.length ? (
        <div className="tn-price-empty">
          <Icon name="tag" size={22} />
          <p className="tn-price-empty-head">{filter === "lowest" ? t("Nothing is at its lowest price right now.") : t("Nothing you want is on sale right now.")}</p>
          <p className="tn-price-empty-line">{t("Prices refresh once a day.")}</p>
          {ofKind.length > 0 && filter !== "all" && (
            <Button variant="secondary" onClick={() => setFilter("all")}>
              {t("Show all {}", ofKind.length)}
            </Button>
          )}
          <p className="tn-wish-checked">
            {view.checked} · <Credit itad={view.itad} rates={view.rates} />
          </p>
        </div>
      ) : (
        <div className="tn-wish" data-narrow="">
          <ul className="tn-wish-games" aria-label={t("Deals")}>
            {items.map((item) => (
              <li key={item.appid}>
                <PriceRow item={item} on={item.appid === shown?.appid} onPick={() => setChosen((c) => (c === item.appid ? null : item.appid))} />
                {item.appid === shown?.appid && <div className="tn-wish-inline">{detail(item)}</div>}
              </li>
            ))}
          </ul>
        </div>
      )}
      {view.state === "ready" && view.last_check && <p className="tn-wish-checked tn-price-lastcheck">{view.last_check}</p>}
    </section>
  );
}
