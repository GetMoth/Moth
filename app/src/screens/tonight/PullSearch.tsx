import { useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "../../components/Icon";
import { useShell } from "../../shell/context";
import { gameCommands, useGameTiles } from "../../shell/useGameSearch";
import { t } from "../../i18n/t";

const PULL = 56;

export function PullSearch() {
  const shell = useShell();
  const tiles = useGameTiles();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const field = useRef<HTMLInputElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const refocus = useRef(false);

  const keyCtx = shell.keyCtx;
  useEffect(() => {
    let from: number | null = null;
    const covered = () => {
      const c = keyCtx();
      return c.layerOpen || c.firstRunOpen;
    };
    const start = (e: TouchEvent) => {
      from = window.scrollY <= 0 && !covered() ? (e.touches[0]?.clientY ?? null) : null;
    };
    const move = (e: TouchEvent) => {
      const y = e.touches[0]?.clientY;
      if (from !== null && y !== undefined && !covered() && y - from > PULL) {
        from = null;
        setOpen(true);
      }
    };
    window.addEventListener("touchstart", start, { passive: true });
    window.addEventListener("touchmove", move, { passive: true });
    return () => {
      window.removeEventListener("touchstart", start);
      window.removeEventListener("touchmove", move);
    };
  }, [keyCtx]);

  useEffect(() => {
    if (open) field.current?.focus();
    else if (refocus.current) {
      refocus.current = false;
      trigger.current?.focus();
    }
  }, [open]);

  const results = useMemo(() => gameCommands(tiles, query, shell.openGame), [tiles, query, shell.openGame]);
  const close = () => {
    refocus.current = true;
    setOpen(false);
    setQuery("");
  };

  if (!open)
    return (
      <button ref={trigger} type="button" className="tn-pull" onClick={() => setOpen(true)}>
        <Icon name="magnifying-glass" size={14} />
        {t("Search your library")}
      </button>
    );
  return (
    <div className="tn-pull-box" role="search" onKeyDown={(e) => e.key === "Escape" && close()}>
      <label className="tn-pull-field">
        <Icon name="magnifying-glass" size={16} />
        <input ref={field} className="input" type="search" aria-label={t("Search your library")} placeholder={t("Search your library")} value={query} onChange={(e) => setQuery(e.target.value)} />
        {query && (
          <button type="button" className="tn-pull-clear" aria-label={t("Clear search")} onClick={() => (setQuery(""), field.current?.focus())}>
            <Icon name="x" size={14} />
          </button>
        )}
      </label>
      <button type="button" className="tn-pull-close" onClick={close}>
        {t("Done")}
      </button>
      {query.trim() !== "" && (
        <ul className="tn-pull-list" aria-label={t("Results")}>
          {results.slice(0, 8).map((c) => (
            <li key={c.id}>
              <button type="button" onClick={c.run}>
                <span>{c.label.replace(/^Open /, "")}</span>
                <small>{c.sub}</small>
              </button>
            </li>
          ))}
          {results.length === 0 && <li className="tn-pull-empty">{t("No game matches")}</li>}
        </ul>
      )}
    </div>
  );
}
