import { useEffect, useMemo, useRef, useState } from "react";
import { useApi } from "../../api";
import type { LibraryTile } from "../../bindings/LibraryTile";
import type { UpcomingRelease } from "../../bindings/UpcomingRelease";
import { Button } from "../../components/Button";
import { CoverArt } from "../../components/CoverArt";
import { Icon } from "../../components/Icon";
import { Dialog } from "../../components/Dialog";
import { Input } from "../../components/Input";
import { useLayer } from "../../shell/context";
import { LAYER_RANK } from "../../pad/promptRegistry";
import { promptsFor } from "../../pad/prompts";
import { listKeys, useLineNav } from "../../pad/useLineNav";
import { usePrompts } from "../../pad/usePrompts";
import { dateIn, t, tp } from "../../i18n/t";

const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const RANK: Record<string, number> = { playing: 0, never: 1, aside: 2 };
const DONE = new Set(["finished", "dropped", "endless"]);

type Row = { appid: string; name: string; sub: string; words: string };
type Target = { appid: string; name: string };

const dayLabel = (iso: string | null) => (iso ? dateIn(new Date(`${iso}T12:00:00`), { day: "numeric", month: "short", year: "numeric" }) : t("No date yet"));

/**
 * A goal is set target first. Without `item` the first step lists upcoming releases (soonest first, undated last) and
 * "A date"; with `item` (or once a release is picked) the games step follows: the release's base game first, then the
 * queue in its order, then the other games that can still be finished. Any number of games can race one release;
 * a plain date takes one game. `onPick` gets the games and the release, or `null` for a date goal.
 */
export function GoalPicker({ item, onPick, onClose }: { item: Target | null; onPick: (appids: string[], release: string | null) => void; onClose: () => void }) {
  useLayer("choice", true, onClose);
  usePrompts("choice", promptsFor("choice"), LAYER_RANK + 1);
  const api = useApi();
  const [tiles, setTiles] = useState<LibraryTile[] | null>(null);
  const [upcoming, setUpcoming] = useState<UpcomingRelease[] | null>(null);
  const [target, setTarget] = useState<Target | "date" | null>(item);
  const [query, setQuery] = useState("");
  const [chosen, setChosen] = useState<string[]>([]);
  const list = useRef<HTMLDivElement>(null);
  useLineNav(list, "y");

  useEffect(() => {
    let live = true;
    api.getLibraryView().then(
      (v) => live && setTiles(v.tiles),
      () => live && setTiles([]),
    );
    api.getUpcomingReleases().then(
      (r) => live && setUpcoming(r),
      () => live && setUpcoming([]),
    );
    return () => {
      live = false;
    };
  }, [api]);

  const release = target && target !== "date" ? target : null;
  const baseId = release ? (upcoming?.find((u) => u.appid === release.appid)?.base_library_appid ?? null) : null;

  const { base, first, rest } = useMemo(() => {
    const owned = (tiles ?? []).filter((g) => !g.wishlist && !g.hidden && !g.not_game && !DONE.has(g.status));
    const row = (g: LibraryTile): Row => ({ appid: g.appid, name: g.name, sub: g.meta || g.status_label, words: fold(`${g.name} ${g.search_text}`) });
    const base = owned.filter((g) => g.appid === baseId).map(row);
    const others = owned.filter((g) => g.appid !== baseId);
    const first = others.filter((g) => g.up_next !== null).sort((a, b) => a.up_next! - b.up_next!).map(row);
    const rest = others
      .filter((g) => g.up_next === null)
      .sort((a, b) => (RANK[a.status] ?? 9) - (RANK[b.status] ?? 9) || a.name.localeCompare(b.name))
      .map(row);
    return { base, first, rest };
  }, [tiles, baseId]);

  const q = fold(query.trim());
  const match = (r: Row) => !q || r.words.includes(q);
  const shown = { base: base.filter(match), first: first.filter(match), rest: rest.filter(match) };
  const loading = tiles === null || (target === null && upcoming === null);

  useEffect(() => {
    if (!loading) list.current?.querySelector<HTMLElement>("[role='option']")?.focus();
  }, [loading, target]);

  const done = (appids: string[]) => {
    onClose();
    onPick(appids, release?.appid ?? null);
  };
  const press = (appid: string) => (release ? setChosen((c) => (c.includes(appid) ? c.filter((a) => a !== appid) : [...c, appid])) : done([appid]));
  const gameRow = (r: Row) => {
    const on = chosen.includes(r.appid);
    return (
      <button key={r.appid} type="button" role="option" aria-selected={on} data-line-item="" className="tn-gp-row" onClick={() => press(r.appid)}>
        <span className="tn-gp-cover">
          <CoverArt name={r.name} appid={r.appid} />
        </span>
        <span className="tn-gp-text">
          <span className="tn-gp-name">{r.name}</span>
          {r.sub && <span className="tn-gp-sub">{r.sub}</span>}
        </span>
        {release && (
          <span className="tn-gp-check" aria-hidden="true">
            {on && <Icon name="check" size={16} />}
          </span>
        )}
      </button>
    );
  };
  const group = (label: string, rows: Row[]) =>
    rows.length > 0 && (
      <div role="group" aria-label={label} className="tn-gp-group">
        <span className="tn-gp-head" aria-hidden="true">
          {label}
        </span>
        {rows.map(gameRow)}
      </div>
    );

  if (target === null) {
    const releases = upcoming ?? [];
    return (
      <Dialog title={t("Set a goal")} onClose={onClose} className="tn-gp" closeLabel={t("Close")}>
        <p className="tn-gp-lead">{t("Finish games before a release, or by a date.")}</p>
        <div ref={list} role="listbox" aria-label={t("Finish before")} className="tn-gp-list" aria-busy={upcoming === null} onKeyDown={(e) => void listKeys(e)}>
          {releases.length > 0 && (
            <div role="group" aria-label={t("Coming out")} className="tn-gp-group">
              <span className="tn-gp-head" aria-hidden="true">
                {t("Coming out")}
              </span>
              {releases.map((r) => (
                <button key={r.appid} type="button" role="option" aria-selected={false} data-line-item="" className="tn-gp-row" onClick={() => setTarget({ appid: r.appid, name: r.name })}>
                  <span className="tn-gp-cover">
                    <CoverArt name={r.name} appid={r.appid} />
                  </span>
                  <span className="tn-gp-text">
                    <span className="tn-gp-name">{r.name}</span>
                    <span className="tn-gp-sub">{r.dlc && r.base_name ? t("{} · DLC for {}", dayLabel(r.release_date), r.base_name) : dayLabel(r.release_date)}</span>
                  </span>
                </button>
              ))}
            </div>
          )}
          <div role="group" aria-label={t("Or")} className="tn-gp-group">
            <span className="tn-gp-head" aria-hidden="true">
              {t("Or")}
            </span>
            <button type="button" role="option" aria-selected={false} data-line-item="" className="tn-gp-row" onClick={() => setTarget("date")}>
              <span className="tn-gp-cover tn-gp-icon">
                <Icon name="calendar-blank" size={18} />
              </span>
              <span className="tn-gp-text">
                <span className="tn-gp-name">{t("A date")}</span>
                <span className="tn-gp-sub">{t("Finish one game by a day you pick.")}</span>
              </span>
            </button>
          </div>
          {upcoming === null && <p className="tn-gp-none">{t("Loading…")}</p>}
        </div>
      </Dialog>
    );
  }

  const actions = release ? (
    <>
      <Button variant="ghost" onClick={onClose}>
        {t("Cancel")}
      </Button>
      <Button variant="primary" disabled={chosen.length === 0} onClick={() => done(chosen)}>
        {chosen.length === 0 ? t("Set goal") : tp(chosen.length, "Set goal for {} game", "Set goals for {} games")}
      </Button>
    </>
  ) : undefined;

  return (
    <Dialog title={release ? t("Finish games before {}", release.name) : t("Set a goal for a game")} onClose={onClose} className="tn-gp" closeLabel={t("Close")} actions={actions}>
      <p className="tn-gp-lead">{release ? t("Pick the games to finish before {} comes out.", release.name) : t("Pick a game to finish by a date.")}</p>
      <Input type="search" placeholder={t("Search")} aria-label={t("Search your games")} value={query} onChange={(e) => setQuery(e.target.value)} className="tn-gp-search" />
      <div
        ref={list}
        role="listbox"
        aria-label={t("Your games")}
        aria-multiselectable={release ? true : undefined}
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
        {group(t("Base game"), shown.base)}
        {group(t("Queue"), shown.first)}
        {group(t("Library"), shown.rest)}
        {tiles === null && <p className="tn-gp-none">{t("Loading…")}</p>}
        {tiles !== null && shown.base.length + shown.first.length + shown.rest.length === 0 && <p className="tn-gp-none">{q ? t("No game matches “{}”.", query.trim()) : t("No games to finish yet.")}</p>}
      </div>
    </Dialog>
  );
}
