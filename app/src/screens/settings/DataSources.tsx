import epicLogo from "../../brand/sources/epic-games-store.png";
import gogLogo from "../../brand/sources/gog.png";
import itchLogo from "../../brand/sources/itch-io.svg";
import steamLogo from "../../brand/sources/steam.png";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { useApi } from "../../api";
import { t } from "../../i18n/t";

/** The small tag beside the name: how Moth reaches the source, or that the connector is unofficial. */
type Tag = { text: () => string; unofficial: boolean } | null;

/**
 * Names are brands and stay untranslated. The lines match the website's Data sources page word for word (Steam and IGDB as
 * corrected 2026-11-27: release dates come from Steam). `logo` is only ever the owner's own unedited file, bundled in
 * brand/sources/ (sources in brand/sources/README.md), and only for Steam, Epic Games Store, GOG and itch.io; every other row
 * is text only. The files are white marks, so they sit on a dark chip in every theme instead of being recoloured.
 */
type Source = { name: string; url: string; logo: string | null; tag: Tag; lines: () => string[]; note: boolean };

const KEY: Tag = { text: () => t("Your own key"), unofficial: false };
const UNOFFICIAL: Tag = { text: () => t("Unofficial, experimental"), unofficial: true };
const SIGNIN = () => t("Read from your own account with your sign-in.");

const SOURCES: Source[] = [
  { name: "Steam", url: "https://store.steampowered.com", logo: steamLogo, tag: KEY, lines: () => [t("Game list and play time from the Steam Web API, using your own key. Covers and release dates from Steam.")], note: false },
  { name: "GOG", url: "https://www.gog.com", logo: gogLogo, tag: UNOFFICIAL, lines: () => [t("Library and play time."), SIGNIN()], note: true },
  { name: "Epic Games Store", url: "https://store.epicgames.com", logo: epicLogo, tag: UNOFFICIAL, lines: () => [t("Library, play time and wishlist."), SIGNIN()], note: true },
  { name: "Xbox", url: "https://www.xbox.com", logo: null, tag: { text: () => t("Experimental"), unofficial: true }, lines: () => [t("Library and play time, through your own Microsoft sign-in, or through OpenXBL (xbl.io), a third-party service with its own terms.")], note: false },
  { name: "PlayStation", url: "https://www.playstation.com", logo: null, tag: UNOFFICIAL, lines: () => [t("Library and play time."), SIGNIN()], note: true },
  { name: "Nintendo", url: "https://www.nintendo.com", logo: null, tag: UNOFFICIAL, lines: () => [t("Play time."), SIGNIN()], note: true },
  { name: "itch.io", url: "https://itch.io", logo: itchLogo, tag: KEY, lines: () => [t("Library, read with your own API key.")], note: false },
  { name: "HowLongToBeat", url: "https://howlongtobeat.com", logo: null, tag: null, lines: () => [t("Game lengths from HowLongToBeat.com.")], note: false },
  { name: "IGDB", url: "https://www.igdb.com", logo: null, tag: KEY, lines: () => [t("Game data from IGDB.com: lengths and game info. Uses your own Twitch app key.")], note: false },
  { name: "SteamGridDB", url: "https://www.steamgriddb.com", logo: null, tag: KEY, lines: () => [t("Artwork, read with your own key."), t("Artwork from SteamGridDB.")], note: false },
  { name: "IsThereAnyDeal", url: "https://isthereanydeal.com", logo: null, tag: KEY, lines: () => [t("Wishlist prices and price history, read with your own key."), t("Prices from IsThereAnyDeal.com. Moth is not affiliated with IsThereAnyDeal.")], note: false },
  { name: "CheapShark", url: "https://www.cheapshark.com", logo: null, tag: null, lines: () => [t("Store prices without a key, in US dollars, converted to your currency.")], note: false },
  { name: "ExchangeRate-API", url: "https://www.exchangerate-api.com", logo: null, tag: null, lines: () => [t("Exchange rates for prices that come in US dollars.")], note: false },
];

function Row({ s }: { s: Source }) {
  const api = useApi();
  const toast = useToast();
  return (
    <li className="st-source">
      <div className="st-source-body">
        <div className="st-source-top">
          {s.logo && (
            <span className="st-source-mark" aria-hidden="true">
              <img src={s.logo} alt="" />
            </span>
          )}
          <button type="button" className="st-source-name" onClick={() => void api.openLink(s.url).catch((e: unknown) => toast(messageOf(e)))}>
            {s.name}
            <Icon name="arrow-up-right" size={13} />
          </button>
          {s.tag && <span className={s.tag.unofficial ? "m-unofficial" : "st-source-tag"}>{s.tag.text()}</span>}
        </div>
        {s.lines().map((line, i) => (
          <p key={line} className={i === 0 ? "st-source-what" : "st-source-note"}>
            {line}
          </p>
        ))}
        {s.note && <p className="st-source-note">{t("Unofficial and experimental. Not provided or approved by the company, which may block it or change its service at any time.")}</p>}
      </div>
    </li>
  );
}

/** Every service Moth reads: its name (a link to its site), what Moth takes from it and how. Text and marks only; no wording of permission or partnership. */
export function DataSources() {
  return (
    <section className="st-sources-wrap" data-testid="data-sources" aria-labelledby="st-sources-head">
      <h3 className="st-sources-head" id="st-sources-head">
        {t("Data sources")}
      </h3>
      <ul className="st-sources">
        {SOURCES.map((s) => (
          <Row key={s.name} s={s} />
        ))}
      </ul>
      <p className="st-sources-legal">
        {t(
          "Moth is an independent app. It is not made by, connected to, or endorsed by Valve, Steam, GOG, Epic Games, Microsoft, Xbox, Sony Interactive Entertainment, PlayStation, Nintendo, IsThereAnyDeal, CheapShark, ExchangeRate-API, HowLongToBeat, IGDB, Twitch or SteamGridDB. All product names, logos and brands belong to their respective owners and are used only to say which service a game came from.",
        )}
      </p>
      <p className="st-sources-legal">{t("Steam and the Steam logo are trademarks and/or registered trademarks of Valve Corporation.")}</p>
    </section>
  );
}
