import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { SwapView } from "../bindings/SwapView";
import { Button } from "../components/Button";
import { coverImage, useCoverUrlsVersion } from "../components/coverImage";
import { Dialog } from "../components/Dialog";
import { LoadFailed } from "../components/LoadFailed";
import { useToast } from "../components/toast-context";
import { useShell } from "../shell/context";
import { useSingleFlight } from "../shell/useSingleFlight";
import { messageOf } from "../shell/useUndoable";
import { t } from "../i18n/t";

const thumb = (name: string, appid: string) => ({ backgroundImage: coverImage(name, appid) });

export function SwapDialog({ onClose }: { onClose: () => void }) {
  useCoverUrlsVersion();
  const api = useApi();
  const toast = useToast();
  const { bumpRevision } = useShell();
  const [view, setView] = useState<SwapView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const seq = useRef(0);
  const load = useCallback(() => {
    const id = ++seq.current;
    return api.getSwapView().then(
      (v) => {
        if (id !== seq.current) return;
        setView(v);
        setError(null);
      },
      (e: unknown) => id === seq.current && setError(messageOf(e)),
    );
  }, [api]);
  useEffect(() => {
    void load();
  }, [load]);

  const { once } = useSingleFlight();
  const pick = (appid: string, name: string) =>
    once(() =>
      api.liveSwap(appid).then(
        () => {
          bumpRevision();
          toast(t("Moved the session to {}.", name));
          onClose();
        },
        (e: unknown) => toast(messageOf(e)),
      ),
    );

  return (
    <Dialog title={view?.title ?? t("What are you playing?")} onClose={onClose} actions={<Button variant="ghost" onClick={onClose}>{t("Cancel")}</Button>}>
      {error && <LoadFailed message={error} onRetry={() => {
          setError(null);
          void load();
        }} />}
      {view && (
        <div className="dg-stack">
          <div>{view.body}</div>
          {view.current && (
            <div className="dg-cur">
              <span className="dg-thumb" style={thumb(view.current.name, view.current.appid)} />
              <span className="dg-text">
                <span>{view.current.label}</span>
                <span>{view.current.name}</span>
              </span>
            </div>
          )}
          <div className="dg-list">
            {view.candidates.map((c) => (
              <button key={c.appid} type="button" className="dg-pick" onClick={() => pick(c.appid, c.name)}>
                <span className="dg-thumb" style={thumb(c.name, c.appid)} />
                <span className="dg-text">
                  <span>{c.name}</span>
                  <span>{c.meta}</span>
                </span>
              </button>
            ))}
          </div>
        </div>
      )}
    </Dialog>
  );
}
