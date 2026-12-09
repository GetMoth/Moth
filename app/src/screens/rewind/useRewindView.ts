import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { RewindScope } from "../../bindings/RewindScope";
import type { RewindView } from "../../bindings/RewindView";
import { messageOf } from "../../shell/useUndoable";

export type RewindLoad = { view: RewindView | null; error: string | null };

export function useRewindView(scope: RewindScope): RewindLoad & { retry: () => void } {
  const api = useApi();
  const [load, setLoad] = useState<RewindLoad>({ view: null, error: null });
  const [attempt, setAttempt] = useState(0);
  const key = JSON.stringify(scope);
  useEffect(() => {
    let live = true;
    api.getRewindView(JSON.parse(key) as RewindScope).then(
      (view) => live && setLoad({ view, error: null }),
      (e: unknown) => live && setLoad({ view: null, error: messageOf(e) }),
    );
    return () => {
      live = false;
    };
  }, [api, key, attempt]);
  const retry = () => {
    setLoad({ view: null, error: null });
    setAttempt((n) => n + 1);
  };
  return { ...load, retry };
}
