import { useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import { refreshCovers } from "../api/covers";
import { MothError } from "../api/errors";
import type { CoverSearchView } from "../bindings/CoverSearchView";
import type { PickerSource } from "../bindings/PickerSource";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Tabs } from "../components/Tabs";
import { t } from "../i18n/t";
import { useSingleFlight } from "../shell/useSingleFlight";
import { messageOf, useUndoable } from "../shell/useUndoable";

type Search = { view: CoverSearchView | null; error: string | null };


function useCoverSearch(appid: string, source: PickerSource): Search & { retry: () => void } {
  const api = useApi();
  const [found, setFound] = useState<Record<string, Search>>({});
  const [round, setRound] = useState(0);
  const asked = useRef(new Set<string>());
  const latest = useRef(new Map<string, number>());
  useEffect(() => {
    const id = `${appid}:${source}`;
    if (asked.current.has(id)) return;
    asked.current.add(id);
    const seq = (latest.current.get(id) ?? 0) + 1;
    latest.current.set(id, seq);
    const current = () => latest.current.get(id) === seq;
    setFound((f) => ({ ...f, [id]: { view: null, error: null } }));
    (source === "sgdb" ? api.searchSgdbCoverOptions(appid) : api.searchCoverOptions(appid)).then(
      (view) => {
        if (current()) setFound((f) => ({ ...f, [id]: { view, error: null } }));
      },
      (e: unknown) => {
        if (!current()) return;
        asked.current.delete(id);
        setFound((f) => ({ ...f, [id]: { view: null, error: messageOf(e) } }));
      },
    );
  }, [api, appid, source, round]);
  const retry = () => {
    const id = `${appid}:${source}`;
    const now = found[id];
    if (now && !now.view && !now.error) return;
    asked.current.delete(id);
    setFound((f) => Object.fromEntries(Object.entries(f).filter(([k]) => k !== id)));
    setRound((r) => r + 1);
  };
  return { ...(found[`${appid}:${source}`] ?? { view: null, error: null }), retry };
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
  const [source, setSource] = useState<PickerSource>("lutris");
  const { view, error: searchError, retry } = useCoverSearch(appid, source);
  const id = `${appid}:${source}`;
  const [pickError, setPickError] = useState<{ id: string; message: string } | null>(null);
  const error = searchError ?? (pickError?.id === id ? pickError.message : null);
  const { once, busy } = useSingleFlight();

  const choose = (index: number) =>
    once(async () => {
      const at = id;
      setPickError(null);
      const done = await undoable(async () => {
        try {
          return await api.chooseCover(appid, source, index);
        } catch (e) {
          if (!(e instanceof MothError && e.code === "picture_gone")) throw e;
          setPickError({ id: at, message: messageOf(e) });
          return null;
        }
      });
      if (!done) return;
      await refreshCovers(api);
      onClose();
    });

  return (
    <Dialog title={view?.title ?? t("Choose a cover")} onClose={onClose} actions={<Button variant="ghost" onClick={onClose}>{t("Close")}</Button>}>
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
        {!view && !error && <span className="dg-warn" role="status">{t("Searching…")}</span>}
        {error && <span className="dg-warn" role="alert">{error}</span>}
        {error && <Button variant="ghost" onClick={() => { setPickError(null); retry(); }}>{t("Search again")}</Button>}
        {view && <span>{view.body}</span>}
        {view && view.options.length === 0 && <span className="dg-warn">{view.empty_text}</span>}
        <div className="dg-covers" aria-busy={busy}>
          {view?.options.map((o) => (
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
