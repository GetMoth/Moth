import { useId, useMemo, useRef, useState } from "react";
import { Button } from "../../components/Button";
import { coverImage } from "../../components/coverImage";
import { Dialog } from "../../components/Dialog";
import { Input } from "../../components/Input";
import { matchesQuery } from "../library/filtering";
import { useGameTilesState } from "../../shell/useGameSearch";
import { t } from "../../i18n/t";

const MAX_SHOWN = 24;

export type AddToQueueDialogProps = {
  queued: ReadonlySet<string>;
  onPick: (appid: string) => void;
  onClose: () => void;
};

/** Inline game picker opened from the Queue header to add a game without leaving Tonight. */
export function AddToQueueDialog({ queued, onPick, onClose }: AddToQueueDialogProps) {
  const { tiles, loading, error, retry } = useGameTilesState();
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const listId = useId();
  const listRef = useRef<HTMLDivElement>(null);
  const eligible = useMemo(() => tiles.filter((tile) => !tile.hidden && !tile.not_game && !tile.wishlist && !queued.has(tile.appid)), [tiles, queued]);
  const matches = useMemo(() => {
    const q = query.trim();
    const list = q ? eligible.filter((tile) => matchesQuery(tile.search_text, q)) : eligible;
    return list.slice(0, MAX_SHOWN);
  }, [eligible, query]);
  const safeIndex = Math.min(activeIndex, Math.max(0, matches.length - 1));

  const move = (next: number) => {
    if (matches.length === 0) return;
    const clamped = Math.max(0, Math.min(matches.length - 1, next));
    setActiveIndex(clamped);
    const el = listRef.current?.querySelector<HTMLElement>(`#${CSS.escape(`${listId}-${clamped}`)}`);
    el?.scrollIntoView?.({ block: "nearest" });
  };

  return (
    <Dialog title={t("Add to queue")} closeLabel={t("Close")} onClose={onClose}>
      <div className="dg-stack">
        <Input
          type="search"
          aria-label={t("Search your games")}
          placeholder={t("Search your games")}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setActiveIndex(0);
          }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (e.key === "ArrowDown") {
              e.preventDefault();
              move(safeIndex + 1);
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              move(safeIndex - 1);
            } else if (e.key === "Enter" && matches[safeIndex]) {
              e.preventDefault();
              onPick(matches[safeIndex].appid);
            }
          }}
        />
        {loading ? (
          <p className="dg-warn" aria-busy="true">
            {t("Loading…")}
          </p>
        ) : error && tiles.length === 0 ? (
          <div className="dg-stack" role="alert">
            <p className="dg-warn">{error}</p>
            <div>
              <Button variant="secondary" size="sm" onClick={retry}>
                {t("Try again")}
              </Button>
            </div>
          </div>
        ) : matches.length > 0 ? (
          <div
            ref={listRef}
            id={listId}
            className="dg-list"
            role="listbox"
            aria-label={t("Results")}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                const next = Math.min(matches.length - 1, safeIndex + 1);
                move(next);
                listRef.current?.querySelector<HTMLButtonElement>(`#${CSS.escape(`${listId}-${next}`)}`)?.focus();
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                const next = Math.max(0, safeIndex - 1);
                move(next);
                listRef.current?.querySelector<HTMLButtonElement>(`#${CSS.escape(`${listId}-${next}`)}`)?.focus();
              } else if (e.key === "Home") {
                e.preventDefault();
                move(0);
                listRef.current?.querySelector<HTMLButtonElement>(`#${CSS.escape(`${listId}-0`)}`)?.focus();
              } else if (e.key === "End") {
                e.preventDefault();
                const last = matches.length - 1;
                move(last);
                listRef.current?.querySelector<HTMLButtonElement>(`#${CSS.escape(`${listId}-${last}`)}`)?.focus();
              }
            }}
          >
            {matches.map((tile, i) => (
              <button
                key={tile.appid}
                id={`${listId}-${i}`}
                type="button"
                role="option"
                aria-selected={i === safeIndex}
                data-active={i === safeIndex || undefined}
                className="dg-pick"
                onMouseEnter={() => setActiveIndex(i)}
                onFocus={() => setActiveIndex(i)}
                onClick={() => onPick(tile.appid)}
              >
                <span className="dg-thumb" style={{ backgroundImage: coverImage(tile.name, tile.appid, 240) }} />
                <span className="dg-text">
                  <span>{tile.name}</span>
                  <span>{tile.meta}</span>
                </span>
              </button>
            ))}
          </div>
        ) : (
          <p className="dg-warn">{query.trim() ? t("No game matches “{}”.", query.trim()) : t("No games")}</p>
        )}
      </div>
    </Dialog>
  );
}
