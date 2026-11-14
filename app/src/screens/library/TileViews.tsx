import type { LibraryTile } from "../../bindings/LibraryTile";
import { useState } from "react";
import { useProgressive } from "../../components/useProgressive";
import { ListRow } from "./ListRow";
import { LETTERS, indexForLetter } from "./shelfNav";
import { verticalRailKeys } from "./railKeys";
import { TileCard } from "./TileCard";
import { t } from "../../i18n/t";

export type TileViewProps = {
  /** Shows the A to Z scrubber at the screen edge; the list must be sorted A to Z. */
  letters?: boolean;
  tiles: ReadonlyArray<LibraryTile>;
  selected: ReadonlySet<string>;
  onOpen: (appid: string) => void;
  onToggle: (appid: string) => void;
};

export function CoverGrid({ tiles, selected, onOpen, onToggle, letters }: TileViewProps) {
  const progressive = useProgressive(tiles);
  const [reveal, setReveal] = useState(0);
  const shown = reveal > progressive.length ? tiles.slice(0, reveal) : progressive;
  const jump = (letter: string) => {
    const index = indexForLetter(tiles.map((tile) => tile.name), letter);
    const appid = tiles[index]?.appid;
    setReveal(index + 1);
    requestAnimationFrame(() => {
      const tile = Array.from(document.querySelectorAll<HTMLElement>(".lb-tile[data-appid]")).find((el) => el.dataset.appid === appid);
      tile?.scrollIntoView({ block: "start" });
    });
  };
  const onDrag = (e: React.PointerEvent) => {
    if (e.buttons !== 1) return;
    const hit = document.elementFromPoint(e.clientX, e.clientY);
    const letter = hit instanceof HTMLElement ? hit.dataset.letter : undefined;
    if (letter) jump(letter);
  };
  return (
    <div className="lb-grid">
      {shown.map((tile) => (
        <TileCard key={tile.appid} tile={tile} selected={selected.has(tile.appid)} anySelected={selected.size > 0} onOpen={onOpen} onToggle={onToggle} />
      ))}
      {letters && (
        <div
          className="lb-letters"
          role="group"
          aria-label={t("A to Z")}
          onPointerMove={onDrag}
          onKeyDown={verticalRailKeys}
        >
          {LETTERS.map((l, i) => (
            <button key={l} type="button" tabIndex={i === 0 ? 0 : -1} data-letter={l} aria-label={t("Jump to {}", l)} onClick={() => jump(l)}>
              {l}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

export function ListView({ tiles, selected, onOpen, onToggle }: TileViewProps) {
  const shown = useProgressive(tiles);
  return (
    <div role="list" className="lb-list">
      {shown.map((tile) => (
        <ListRow key={tile.appid} tile={tile} selected={selected.has(tile.appid)} anySelected={selected.size > 0} onOpen={onOpen} onToggle={onToggle} />
      ))}
    </div>
  );
}
