import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { GameChoice } from "../bindings/GameChoice";
import { CoverArt } from "../components/CoverArt";
import { Icon } from "../components/Icon";
import { matchesQuery } from "../screens/library/filtering";
import { useGameTiles } from "../shell/useGameSearch";
import { t } from "../i18n/t";

const SHOWN = 6;

/**
 * The Game field of Log missed play: type a few letters, pick from the matches. The palette's search (`useGameTiles` + the
 * Library's `matchesQuery`, a small typo allowed) finds the games; only games the dialog can log are offered.
 */
export function GamePicker({ games, value, onPick }: { games: ReadonlyArray<GameChoice>; value: string; onPick: (appid: string) => void }) {
  const id = useId();
  const tiles = useGameTiles();
  const [query, setQuery] = useState<string | null>(null);
  const blur = useRef(0);
  useEffect(() => () => window.clearTimeout(blur.current), []);
  const [active, setActive] = useState(0);
  const chosen = games.find((g) => g.appid === value);
  const open = query !== null && query.trim() !== "";
  const matches = useMemo(() => {
    if (!open) return [];
    const byId = new Map(tiles.map((tile) => [tile.appid, tile]));
    return games
      .filter((g) => matchesQuery(byId.get(g.appid)?.search_text ?? g.name.toLowerCase(), query ?? ""))
      .slice(0, SHOWN)
      .map((g) => ({ game: g, sub: byId.get(g.appid)?.status_label ?? "" }));
  }, [games, tiles, query, open]);
  const pick = (appid: string) => {
    onPick(appid);
    setQuery(null);
    setActive(0);
  };
  const keys = (e: KeyboardEvent<HTMLInputElement>) => {
    if (!open) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      setActive((a) => (a + step + matches.length) % Math.max(1, matches.length));
    } else if (e.key === "Enter" && matches[active]) {
      e.preventDefault();
      pick(matches[active].game.appid);
    } else if (e.key === "Escape") {
      e.stopPropagation();
      setQuery(null);
    }
  };
  return (
    <div className="field m-field dg-game">
      <label htmlFor={id}>{t("Game")}</label>
      <div className="dg-game-box">
        {chosen && !open ? (
          <span className="dg-ql-cover dg-game-cover">
            <CoverArt name={chosen.name} appid={chosen.appid} />
          </span>
        ) : (
          <Icon name="magnifying-glass" className="dg-game-icon" />
        )}
        <input
          id={id}
          className="input"
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={open}
          aria-controls={`${id}-list`}
          aria-activedescendant={open && matches[active] ? `${id}-${matches[active].game.appid}` : undefined}
          placeholder={chosen && query === "" ? chosen.name : t("Search your games")}
          autoComplete="off"
          value={query ?? chosen?.name ?? ""}
          onFocus={() => setQuery("")}
          onChange={(e) => {
            setQuery(e.target.value);
            setActive(0);
          }}
          onBlur={() => {
            window.clearTimeout(blur.current);
            blur.current = window.setTimeout(() => setQuery(null), 120);
          }}
          onKeyDown={keys}
        />
      </div>
      {open && (
        <div id={`${id}-list`} className="m-pal-list dg-game-list" role="listbox" aria-label={t("Games")}>
          {matches.map(({ game, sub }, i) => (
            <button
              key={game.appid}
              id={`${id}-${game.appid}`}
              type="button"
              role="option"
              aria-selected={i === active}
              data-active={i === active}
              tabIndex={-1}
              className="m-pal-item"
              onMouseDown={(e) => e.preventDefault()}
              onMouseEnter={() => setActive(i)}
              onClick={() => pick(game.appid)}
            >
              <span className="m-pal-lead dg-ql-cover">
                <CoverArt name={game.name} appid={game.appid} />
              </span>
              <span className="m-pal-text">
                <span className="m-pal-label">{game.name}</span>
                {sub && <span className="m-pal-sub">{sub}</span>}
              </span>
            </button>
          ))}
          {matches.length === 0 && <div className="m-pal-empty">{t("No game matches {}", (query ?? "").trim())}</div>}
        </div>
      )}
    </div>
  );
}
