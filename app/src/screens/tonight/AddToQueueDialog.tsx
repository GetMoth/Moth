import { useMemo, useState } from "react";
import { coverImage } from "../../components/coverImage";
import { Dialog } from "../../components/Dialog";
import { Input } from "../../components/Input";
import { matchesQuery } from "../library/filtering";
import { useGameTiles } from "../../shell/useGameSearch";
import { t } from "../../i18n/t";

const MAX_SHOWN = 24;

export type AddToQueueDialogProps = {
  queued: ReadonlySet<string>;
  onPick: (appid: string) => void;
  onClose: () => void;
};

/** Inline game picker opened from the Queue header to add a game without leaving Tonight. */
export function AddToQueueDialog({ queued, onPick, onClose }: AddToQueueDialogProps) {
  const tiles = useGameTiles();
  const [query, setQuery] = useState("");
  const eligible = useMemo(() => tiles.filter((tile) => !tile.hidden && !tile.not_game && !tile.wishlist && !queued.has(tile.appid)), [tiles, queued]);
  const matches = useMemo(() => {
    const q = query.trim();
    const list = q ? eligible.filter((tile) => matchesQuery(tile.search_text, q)) : eligible;
    return list.slice(0, MAX_SHOWN);
  }, [eligible, query]);

  return (
    <Dialog title={t("Add to queue")} closeLabel={t("Close")} onClose={onClose}>
      <div className="dg-stack">
        <Input
          type="search"
          aria-label={t("Search your games")}
          placeholder={t("Search your games")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && matches[0]) {
              e.preventDefault();
              onPick(matches[0].appid);
            }
          }}
        />
        <div className="dg-list" role="listbox" aria-label={t("Results")}>
          {matches.map((tile) => (
            <button key={tile.appid} type="button" role="option" aria-selected={false} className="dg-pick" onClick={() => onPick(tile.appid)}>
              <span className="dg-thumb" style={{ backgroundImage: coverImage(tile.name, tile.appid, 240) }} />
              <span className="dg-text">
                <span>{tile.name}</span>
                <span>{tile.meta}</span>
              </span>
            </button>
          ))}
          {matches.length === 0 && (
            <p className="dg-warn">{query.trim() ? t("No game matches “{}”.", query.trim()) : t("No games")}</p>
          )}
        </div>
      </div>
    </Dialog>
  );
}
