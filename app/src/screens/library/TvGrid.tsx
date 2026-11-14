import { useEffect, useState, type CSSProperties } from "react";
import type { LibraryTile } from "../../bindings/LibraryTile";
import { useProgressive } from "../../components/useProgressive";
import { useStops } from "../../pad/useStops";
import { useDisplay } from "../../shell/display";
import { LETTERS, indexForLetter, letterOf } from "./shelfNav";
import { verticalRailKeys } from "./railKeys";
import { TvCover } from "./TvCover";
import { t } from "../../i18n/t";

export type TvGridProps = {
  tiles: ReadonlyArray<LibraryTile>;
  selected: ReadonlySet<string>;
  selecting: boolean;
  /** The first cover is the page's start target (when there are no shelves above). */
  start: boolean;
  /** Draw the A to Z strip (the list is sorted A to Z). */
  letters: boolean;
  onActivate: (appid: string) => void;
};

const FIRST = 60;
export const TV_COLUMNS = 6;
export const DECK_COLUMNS = 5;

/** The All games grid: 6 covers a row on a TV, 5 on a Deck (the CSS sets the columns). */
export function TvGrid({ tiles, selected, selecting, start, letters, onActivate }: TvGridProps) {
  const stops = useStops();
  const { deck } = useDisplay();
  const columns = deck ? DECK_COLUMNS : TV_COLUMNS;
  const progressive = useProgressive(tiles, FIRST, FIRST);
  const [reveal, setReveal] = useState(0);
  const [here, setHere] = useState<string | null>(null);
  const shown = reveal > progressive.length ? tiles.slice(0, reveal) : progressive;

  useEffect(() => {
    const onFocus = (e: FocusEvent) => {
      const el = e.target instanceof HTMLElement ? e.target.closest<HTMLElement>("[data-grid] [data-game]") : null;
      setHere(el ? (el.getAttribute("aria-label") ?? null) : null);
    };
    document.addEventListener("focusin", onFocus);
    return () => document.removeEventListener("focusin", onFocus);
  }, []);

  const jump = (letter: string) => {
    const index = indexForLetter(tiles.map((tile) => tile.name), letter);
    setReveal(index + 1);
    const appid = tiles[index]?.appid;
    requestAnimationFrame(() => Array.from(document.querySelectorAll<HTMLElement>("[data-grid] [data-game]")).find((el) => el.dataset.game === appid)?.focus());
  };

  const current = here ? letterOf(here) : null;
  return (
    <div className="lbtv-allwrap">
      <div className="lbtv-grid" data-grid="" data-nav-row="all" data-columns={columns} style={{ "--cols": columns } as CSSProperties}>
        {shown.map((tile, i) => (
          <TvCover key={tile.appid} cover={tile} attrs={stops.stop("lib", tile.appid, "all", start && i === 0)} selected={selecting ? selected.has(tile.appid) : null} onActivate={onActivate} />
        ))}
      </div>
      {letters && (
        <div className="lbtv-letters" aria-label={t("A to Z")} role="group" onKeyDown={verticalRailKeys} {...stops.skip}>
          {LETTERS.map((l, i) => (
            <button key={l} type="button" tabIndex={i === 0 ? 0 : -1} className="lbtv-letter" data-on={current === l || undefined} aria-label={t("Jump to {}", l)} onClick={() => jump(l)}>
              {l}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
