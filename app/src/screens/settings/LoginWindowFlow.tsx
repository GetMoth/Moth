import { useEffect, useRef } from "react";
import { useApi } from "../../api";
import type { LoginWindowCopy } from "../../bindings/LoginWindowCopy";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";

export type LoginWindowFlowProps = { store: string; copy: LoginWindowCopy; onClose: () => void; onConnected: () => void; onFallback: () => void };

/**
 * GOG and Epic: Moth opens its own sign-in window and picks the code up itself. This is only the
 * small "waiting" card with Cancel and the paste fallback; the words are Rust's `LoginWindowCopy`
 * and the result's toast is Rust's too.
 */
export function LoginWindowFlow({ store, copy, onClose, onConnected, onFallback }: LoginWindowFlowProps) {
  const api = useApi();
  const toast = useToast();
  const open = useRef(true);
  const done = useRef({ onClose, onConnected });
  useEffect(() => {
    done.current = { onClose, onConnected };
  });

  useEffect(() => {
    open.current = true;
    const off = api.onStoreConnected((result) => {
      if (result.store !== store || !open.current) return;
      open.current = false;
      toast(result.message);
      if (result.ok) done.current.onConnected();
      done.current.onClose();
    });
    api.storeLoginStart(store).catch((e: unknown) => {
      if (!open.current) return;
      open.current = false;
      toast(messageOf(e));
      done.current.onClose();
    });
    return () => {
      const stillWaiting = open.current;
      open.current = false;
      off();
      if (stillWaiting) void api.storeLoginCancel().catch(() => undefined);
    };
  }, [api, store, toast]);

  const leave = (then: () => void) => {
    open.current = false;
    void api.storeLoginCancel().catch(() => undefined);
    then();
  };

  return (
    <div className="st-sync" role="status" data-ok="true">
      <Icon name="hourglass" size={22} />
      <span className="st-row-text">
        <span className="st-row-label">{copy.waiting}</span>
        <span className="st-row-sub">{copy.hint}</span>
        <button type="button" className="st-link" onClick={() => leave(onFallback)}>
          {copy.fallback}
        </button>
      </span>
      <Button variant="ghost" onClick={() => leave(onClose)}>
        {copy.cancel}
      </Button>
    </div>
  );
}
