import { useCallback } from "react";
import { useApi } from "../api";
import { messageOf } from "../api/errors";
import { useToast } from "../components/toast-context";
import { useShell } from "./context";
import { useOverlays } from "./overlayContext";
import { forgetChange, rememberChange } from "./recentChangesState";
import { t } from "../i18n/t";

export { messageOf };

/** The toast for a finished change with one Undo that reverts every token, last change first; a failed Undo says why. */
export function useUndoToast() {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision } = useShell();
  return useCallback(
    (text: string, tokens: (string | null)[]) => {
      const live = tokens.filter((t): t is string => !!t).reverse();
      const remembered = rememberChange(text, live);
      const undo = async () => {
        try {
          for (const token of live) await api.undo(token);
        } catch (e) {
          toast(messageOf(e));
        }
        if (remembered !== null) forgetChange(remembered);
        bumpRevision();
      };
      toast(text, live.length ? { undo: () => void undo() } : undefined);
    },
    [api, toast, bumpRevision],
  );
}

/** Runs a mutation, tells the shell data changed, and shows the toast with Undo; resolves null when it failed (the toast says why)
 * or when the mutation answered null (nothing happened, for example a file dialog that was closed).
 * The text is the change's own `toast`; `message` only overrides it for changes that carry none. */
export function useUndoable() {
  const toast = useToast();
  const { bumpRevision } = useShell();
  const { takeDeclinedNote } = useOverlays();
  const showUndo = useUndoToast();
  return useCallback(
    async <T extends { undo: string | null; toast?: string }>(run: () => Promise<T | null>, message?: string | ((done: T) => string), onError?: (message: string) => void): Promise<T | null> => {
      try {
        const done = await run();
        if (!done) return null;
        bumpRevision();
        const text = takeDeclinedNote() ?? (typeof message === "function" ? message(done) : (done.toast ?? message ?? t("Done.")));
        showUndo(text, [done.undo]);
        return done;
      } catch (e) {
        takeDeclinedNote();
        if (onError) onError(messageOf(e));
        else toast(messageOf(e));
        return null;
      }
    },
    [bumpRevision, toast, takeDeclinedNote, showUndo],
  );
}
