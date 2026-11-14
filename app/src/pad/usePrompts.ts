import { useContext, useEffect, useMemo } from "react";
import { ShellContext } from "../shell/context";
import { promptSignature, type Prompt } from "./prompts";

/** Registers what the buttons do on the current screen; the prompt bar shows the front-most registration while the controller is in use. */
export function usePrompts(key: string, prompts: ReadonlyArray<Prompt>, rank = 0) {
  const registry = useContext(ShellContext)?.prompts;
  const sig = promptSignature(prompts);
  const stable = useMemo(() => prompts, [sig]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    registry?.set(key, stable, rank);
  }, [registry, key, stable, rank]);
  useEffect(() => () => registry?.delete(key), [registry, key]);
}
