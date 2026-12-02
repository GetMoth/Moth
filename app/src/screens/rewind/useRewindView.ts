import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { RewindScope } from "../../bindings/RewindScope";
import type { RewindView } from "../../bindings/RewindView";
import { messageOf } from "../../shell/useUndoable";

export type RewindLoad = { view: RewindView | null; error: string | null };

export function useRewindView(scope: RewindScope): RewindLoad {
  const api = useApi();
  const [load, setLoad] = useState<RewindLoad>({ view: null, error: null });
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
  }, [api, key]);
  return load;
}
