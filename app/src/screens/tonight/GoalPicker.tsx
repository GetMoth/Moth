import { useEffect, useMemo, useRef, useState } from "react";
import { useApi } from "../../api";
import type { LibraryTile } from "../../bindings/LibraryTile";
import { CoverArt } from "../../components/CoverArt";
import { Dialog } from "../../components/Dialog";
import { Input } from "../../components/Input";
import { useLayer } from "../../shell/context";
import { LAYER_RANK } from "../../pad/promptRegistry";
import { promptsFor } from "../../pad/prompts";
import { listKeys, useLineNav } from "../../pad/useLineNav";
import { usePrompts } from "../../pad/usePrompts";
import { t } from "../../i18n/t";

const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const RANK: Record<string, number> = { playing: 0, endless: 1, never: 2, aside: 3, dropped: 4, finished: 5 };

type Row = { appid: string; name: string; sub: string; words: string };

/** Pick any owned game for a goal: Up next first, in its order, then the rest of the library. With `item`, the goal is to beat it before `item` is out. */
export function GoalPicker({ item, onPick, onClose }: { item: { appid: string; name: string } | null; onPick: (appid: string) => void; onClose: () => void }) {
  useLayer("choice", true, onClose);
  usePrompts("choice", promptsFor("choice"), LAYER_RANK + 1);
  const api = useApi();
  const [tiles, setTiles] = useState<LibraryTile[] | null>(null);
  const [query, setQuery] = useState("");
  const list = useRef<HTMLDivElement>(null);
  useLineNav(list, "y");

  useEffect(() => {
    let live = true;
    api.getLibraryView().then(
      (v) => live && setTiles(v.tiles),
      () => live && setTiles([]),
    );
    return () => {
      live = false;
    };
  }, [api]);

  const { first, rest } = useMemo(() => {
    const owned = (tiles ?? []).filter((g) => !g.wishlist && !g.hidden && !g.not_game);
    const row = (g: LibraryTile): Row => ({ appid: g.appid, name: g.name, sub: g.meta || g.status_label, words: fold(`${g.name} ${g.search_text}`) });
    const first = owned.filter((g) => g.up_next !== null).sort((a, b) => a.up_next! - b.up_next!).map(row);
    const rest = owned
      .filter((g) => g.up_next === null)
      .sort((a, b) => (RANK[a.status] ?? 9) - (RANK[b.status] ?? 9) || a.name.localeCompare(b.name))
      .map(row);
    return { first, rest };
  }, [tiles]);

  const q = fold(query.trim());
  const match = (r: Row) => !q || r.words.includes(q);
  const shownFirst = first.filter(match);
  const shownRest = rest.filter(match);

  useEffect(() => {
    if (tiles) list.current?.querySelector<HTMLElement>("[role='option']")?.focus();
  }, [tiles]);

  const pick = (appid: string) => {
    onClose();
    onPick(appid);
  };
  const rowOf = (r: Row) => (
    <button key={r.appid} type="button" role="option" aria-selected={false} data-line-item="" className="tn-gp-row" onClick={() => pick(r.appid)}>
      <span className="tn-gp-cover">
        <CoverArt name={r.name} appid={r.appid} />
      </span>
      <span className="tn-gp-text">
        <span className="tn-gp-name">{r.name}</span>
        {r.sub && <span className="tn-gp-sub">{r.sub}</span>}
      </span>
    </button>
  );

  return (
    <Dialog title={item ? t("Beat a game before {}", item.name) : t("Set a goal for a game")} onClose={onClose} className="tn-gp" closeLabel={t("Close")}>
      <p className="tn-gp-lead">{item ? t("Pick a game to finish before {} comes out. Tonight tracks what's left and the hours a week it needs.", item.name) : t("Pick a game to finish by a date, or before something comes out. Tonight tracks what's left and the hours a week it needs.")}</p>
      <Input type="search" placeholder={t("Search")} aria-label={t("Search your games")} value={query} onChange={(e) => setQuery(e.target.value)} className="tn-gp-search" />
      <div
        ref={list}
        role="listbox"
        aria-label={t("Your games")}
        className="tn-gp-list"
        aria-busy={tiles === null}
        onKeyDown={(e) => {
          if (listKeys(e)) return;
          if (e.key.length !== 1 || e.ctrlKey || e.metaKey || e.altKey || e.key === " ") return;
          e.preventDefault();
          setQuery((v) => v + e.key);
          list.current?.closest(".dialog")?.querySelector<HTMLInputElement>("input[type='search']")?.focus();
        }}
      >
        {shownFirst.length > 0 && (
          <div role="group" aria-label={t("Up next")} className="tn-gp-group">
            <span className="tn-gp-head" aria-hidden="true">{t("Up next")}</span>
            {shownFirst.map(rowOf)}
          </div>
        )}
        {shownRest.length > 0 && (
          <div role="group" aria-label={t("Library")} className="tn-gp-group">
            <span className="tn-gp-head" aria-hidden="true">{t("Library")}</span>
            {shownRest.map(rowOf)}
          </div>
        )}
        {tiles === null && <p className="tn-gp-none">{t("Loading…")}</p>}
        {tiles !== null && shownFirst.length + shownRest.length === 0 && <p className="tn-gp-none">{q ? t("No game matches “{}”.", query.trim()) : t("No games in your library yet.")}</p>}
      </div>
    </Dialog>
  );
}
