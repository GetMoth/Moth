import { useEffect } from "react";
import type { LibraryTile } from "../../bindings/LibraryTile";
import { CoverArt } from "../../components/CoverArt";
import { Icon } from "../../components/Icon";
import { Keyboard } from "../../pad/Keyboard";
import { useStops } from "../../pad/useStops";
import { t, tp } from "../../i18n/t";

export const SEARCH_RESULTS = 3;

export type TvSearchProps = {
  query: string;
  onQuery: (q: string) => void;
  results: ReadonlyArray<LibraryTile>;
  onActivate: (appid: string) => void;
  /** Menu or the Show results key: leave the keyboard and list every match. */
  onShow: () => void;
  onClose: () => void;
};

/** Library search on a TV (frame 1k): the text, a row of matches that updates as you type, and the keyboard with focus on it. */
export function TvSearch({ query, onQuery, results, onActivate, onShow, onClose }: TvSearchProps) {
  const stops = useStops();
  const count = results.length;
  useEffect(() => {
    document.scrollingElement?.scrollTo({ top: 0 });
    document.querySelector(".m-main")?.scrollTo?.({ top: 0 });
  }, []);
  return (
    <div className="lbtv-search">
      <label className="lbtv-field">
        <Icon name="magnifying-glass" />
        <input className="lbtv-field-input" type="search" inputMode="none" aria-label={t("Find a game")} placeholder={t("Game, genre, store, status or shelf")} value={query} onChange={(e) => onQuery(e.target.value)} {...stops.skip} />
        <span className="lbtv-field-count" role="status">
          {count === 0 ? t("No games") : tp(count, "{} game", "{} games")}
        </span>
      </label>
      <div className="lbtv-results" aria-label={t("Matches")}>
        {results.slice(0, SEARCH_RESULTS).map((tile) => (
          <button key={tile.appid} type="button" className="lbtv-result" {...stops.stop("res", tile.appid)} onClick={() => onActivate(tile.appid)}>
            <span className="lbtv-result-cover">
              <CoverArt name={tile.name} appid={tile.appid} />
            </span>
            <span className="lbtv-result-text">
              <span className="lbtv-name">{tile.name}</span>
              <span className="lbtv-meta">{tile.meta}</span>
            </span>
          </button>
        ))}
      </div>
      <Keyboard value={query} onChange={onQuery} onSubmit={onShow} onClose={onClose} autoFocus />
    </div>
  );
}
