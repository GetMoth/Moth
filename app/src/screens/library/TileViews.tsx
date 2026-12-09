import type { LibraryTile } from "../../bindings/LibraryTile";
import { useMemo, useRef } from "react";
import { useWindowed } from "../../components/useWindowed";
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

const appidOf = (tile: LibraryTile) => tile.appid;

export function CoverGrid({ tiles, selected, onOpen, onToggle, letters }: TileViewProps) {
  const ref = useRef<HTMLDivElement>(null);
  const { shown, style, reveal } = useWindowed(tiles, ref, ".lb-tile", appidOf, "data-appid");
  const tileNames = useMemo(() => tiles.map((tile) => tile.name), [tiles]);
  const jump = (letter: string) => reveal(indexForLetter(tileNames, letter));
  const onDrag = (e: React.PointerEvent) => {
    if (e.buttons !== 1) return;
    const hit = document.elementFromPoint(e.clientX, e.clientY);
    const letter = hit instanceof HTMLElement ? hit.dataset.letter : undefined;
    if (letter) jump(letter);
  };
  return (
    <div ref={ref} className="lb-grid" style={style}>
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
  const ref = useRef<HTMLDivElement>(null);
  const { shown, style } = useWindowed(tiles, ref, ".lb-row", appidOf, "data-appid");
  return (
    <div ref={ref} role="list" className="lb-list" style={style}>
      {shown.map((tile) => (
        <ListRow key={tile.appid} tile={tile} selected={selected.has(tile.appid)} anySelected={selected.size > 0} onOpen={onOpen} onToggle={onToggle} />
      ))}
    </div>
  );
}
