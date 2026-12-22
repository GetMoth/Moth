import { useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import { refreshCovers } from "../api/covers";
import { MothError } from "../api/errors";
import type { CoverSearchView } from "../bindings/CoverSearchView";
import type { PickerSource } from "../bindings/PickerSource";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Input } from "../components/Input";
import { Tabs } from "../components/Tabs";
import { t } from "../i18n/t";
import { useSingleFlight } from "../shell/useSingleFlight";
import { messageOf, useUndoable } from "../shell/useUndoable";

type Search = { view: CoverSearchView | null; error: string | null };
type CachedSearch = Search & { query: string };

const SKELETON_SLOTS = [0, 1, 2, 3, 4, 5];

function useCoverSearch(appid: string, source: PickerSource, query: string): Search & { retry: () => void } {
  const api = useApi();
  const [found, setFound] = useState<Record<string, CachedSearch>>({});
  const [round, setRound] = useState(0);
  const asked = useRef(new Map<string, string>());
  const latest = useRef(new Map<string, number>());
  const trimmed = query.trim();
  const slotKey = `${appid}:${source}`;
  useEffect(() => {
    const seqMap = latest.current;
    const askedMap = asked.current;
    return () => {
      for (const [k, v] of seqMap.entries()) seqMap.set(k, v + 1);
      askedMap.clear();
    };
  }, []);
  useEffect(() => {
    if (asked.current.get(slotKey) === trimmed) return;
    asked.current.set(slotKey, trimmed);
    const seq = (latest.current.get(slotKey) ?? 0) + 1;
    latest.current.set(slotKey, seq);
    const current = () => latest.current.get(slotKey) === seq;
    setFound((f) => ({ ...f, [slotKey]: { query: trimmed, view: null, error: null } }));
    const req =
      source === "sgdb"
        ? trimmed
          ? api.searchSgdbCoverOptions(appid, trimmed)
          : api.searchSgdbCoverOptions(appid)
        : trimmed
          ? api.searchCoverOptions(appid, trimmed)
          : api.searchCoverOptions(appid);
    req.then(
      (view) => {
        if (current()) setFound((f) => ({ ...f, [slotKey]: { query: trimmed, view, error: null } }));
      },
      (e: unknown) => {
        if (!current()) return;
        asked.current.delete(slotKey);
        setFound((f) => ({ ...f, [slotKey]: { query: trimmed, view: null, error: messageOf(e) } }));
      },
    );
  }, [api, appid, source, trimmed, slotKey, round]);
  const retry = () => {
    const now = found[slotKey];
    if (now && now.query === trimmed && !now.view && !now.error) return;
    asked.current.delete(slotKey);
    setFound((f) => Object.fromEntries(Object.entries(f).filter(([k]) => k !== slotKey)));
    setRound((r) => r + 1);
  };
  const entry = found[slotKey];
  if (entry && entry.query === trimmed) return { view: entry.view, error: entry.error, retry };
  return { view: null, error: null, retry };
}

/** The SteamGridDB tab shows only with a saved key; a locked keychain or any error means no tab. */
function useHasSgdbKey(): boolean {
  const api = useApi();
  const [has, setHas] = useState(false);
  useEffect(() => {
    let live = true;
    api.getSgdbKeySaved().then(
      (saved) => live && setHas(saved),
      () => live && setHas(false),
    );
    return () => {
      live = false;
    };
  }, [api]);
  return has;
}

/** "Choose from search": the lutris.net (or, with a key, SteamGridDB) pictures Rust downloaded as thumbnails. The page sends back only a number. */
export function CoverSearchDialog({ appid, onClose }: { appid: string; onClose: () => void }) {
  const api = useApi();
  const undoable = useUndoable();
  const hasKey = useHasSgdbKey();
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const [source, setSource] = useState<PickerSource>("lutris");
  const [draft, setDraft] = useState("");
  const [edited, setEdited] = useState(false);
  const [submitted, setSubmitted] = useState("");
  const { view, error: searchError, retry } = useCoverSearch(appid, source, submitted);
  const id = `${appid}:${source}:${submitted.trim()}`;
  const [pickError, setPickError] = useState<{ id: string; message: string } | null>(null);
  const error = searchError ?? (pickError?.id === id ? pickError.message : null);
  const { once, busy } = useSingleFlight();
  const loading = !view && !error;
  const emptyOrError = !!error || (!!view && view.options.length === 0);

  const queryText = edited ? draft : (view?.query ?? draft);

  const choose = (index: number) =>
    once(async () => {
      const at = id;
      setPickError(null);
      const done = await undoable(async () => {
        try {
          return await api.chooseCover(appid, source, index);
        } catch (e) {
          if (!(e instanceof MothError && e.code === "picture_gone")) throw e;
          if (mounted.current) setPickError({ id: at, message: messageOf(e) });
          return null;
        }
      });
      if (!done) return;
      await refreshCovers(api);
      if (mounted.current) onClose();
    });

  const pickLocal = () =>
    once(async () => {
      setPickError(null);
      const done = await undoable(() => api.changeCover(appid));
      if (!done) return;
      await refreshCovers(api);
      if (mounted.current) onClose();
    });

  const submitSearch = (e: React.FormEvent) => {
    e.preventDefault();
    const next = queryText.trim();
    if (!next) return;
    setPickError(null);
    if (next === submitted.trim()) retry();
    else setSubmitted(next);
  };

  return (
    <Dialog
      title={view?.title ?? t("Choose a cover")}
      onClose={onClose}
      actions={
        <>
          <Button variant={emptyOrError ? "primary" : "secondary"} icon="image" disabled={busy} onClick={() => void pickLocal()}>
            {t("Choose picture…")}
          </Button>
          <Button variant="ghost" disabled={busy} onClick={onClose}>
            {t("Close")}
          </Button>
        </>
      }
    >
      <div className="dg-stack">
        {hasKey && (
          <Tabs
            variant="sheet"
            label={t("Where to search")}
            value={source}
            onChange={setSource}
            items={[
              { id: "lutris", label: "lutris.net" },
              { id: "sgdb", label: "SteamGridDB" },
            ]}
          />
        )}
        <form className="dg-cover-search" onSubmit={submitSearch}>
          <Input
            aria-label={t("Game name")}
            value={queryText}
            onChange={(e) => {
              setEdited(true);
              setDraft(e.target.value);
            }}
          />
          <Button type="submit" variant="secondary" icon="magnifying-glass" disabled={loading || busy || !queryText.trim()}>
            {t("Search")}
          </Button>
        </form>
        {loading && <span className="dg-warn" role="status">{t("Searching…")}</span>}
        {error && <span className="dg-warn" role="alert">{error}</span>}
        {error && <Button variant="ghost" onClick={() => { setPickError(null); retry(); }}>{t("Search again")}</Button>}
        {view && <span>{view.body}</span>}
        {view && view.options.length === 0 && <span className="dg-warn">{view.empty_text}</span>}
        <div className="dg-covers" aria-busy={busy || loading}>
          {loading
            ? SKELETON_SLOTS.map((n) => (
                <div key={n} className="dg-cover dg-cover-skel" aria-hidden="true">
                  <span className="dg-cover-img" />
                  <span className="dg-cover-skel-line" />
                  <span className="dg-cover-skel-line dg-cover-skel-short" />
                </div>
              ))
            : view?.options.map((o) => (
                <button key={o.index} type="button" className="dg-cover" disabled={busy} aria-label={t("Option {}, {}, {}", o.index + 1, o.title, o.meta)} onClick={() => void choose(o.index)}>
                  <span className="dg-cover-img" data-wide={o.wide} style={{ backgroundImage: `url("${o.url}")` }} />
                  <span className="dg-cover-title">{o.title}</span>
                  <span className="dg-cover-meta">{o.meta}</span>
                </button>
              ))}
        </div>
      </div>
    </Dialog>
  );
}
