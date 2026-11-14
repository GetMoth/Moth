import { useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { SameGameCandidates } from "../bindings/SameGameCandidates";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { PlainInput } from "../components/Input";
import { useToast } from "../components/toast-context";
import { useDebouncedValue } from "../shell/useDebouncedValue";
import { useSingleFlight } from "../shell/useSingleFlight";
import { t } from "../i18n/t";
import { messageOf, useUndoable } from "../shell/useUndoable";

function useCandidates(appid: string, query: string): SameGameCandidates | null {
  const api = useApi();
  const toast = useToast();
  const [view, setView] = useState<SameGameCandidates | null>(null);
  const issued = useRef(0);
  useEffect(() => {
    const id = ++issued.current;
    api.getAddCopyCandidates(appid, query).then(
      (v) => id === issued.current && setView(v),
      (e: unknown) => id === issued.current && toast(messageOf(e)),
    );
  }, [api, toast, appid, query]);
  return view;
}

export function SameGameDialog({ appid, onClose }: { appid: string; onClose: () => void }) {
  const api = useApi();
  const undoable = useUndoable();
  const [query, setQuery] = useState("");
  const view = useCandidates(appid, useDebouncedValue(query, 150));

  const { once } = useSingleFlight();
  const link = (other: string) =>
    once(async () => {
      const done = await undoable(() => api.addCopy(appid, other));
      if (done) onClose();
    });

  return (
    <Dialog title={view?.title ?? t("Same game as…")} onClose={onClose} actions={<Button variant="ghost" onClick={onClose}>{t("Cancel")}</Button>}>
      <div className="dg-stack">
        {view && <span>{view.body}</span>}
        <PlainInput className="input" autoFocus aria-label={t("Search your games")} placeholder={view?.placeholder ?? t("Search your games")} value={query} onChange={(e) => setQuery(e.target.value)} />
        {view && view.results.length === 0 && <span className="dg-warn">{view.empty_text}</span>}
        {view?.results.map((r) => (
          <Button key={r.appid} variant="secondary" className="dg-hit" aria-label={`${r.name}, ${r.meta}`} onClick={() => void link(r.appid)}>
            {r.name} · {r.meta}
          </Button>
        ))}
      </div>
    </Dialog>
  );
}
