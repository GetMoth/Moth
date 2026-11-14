import { useCallback, useState } from "react";
import { useApi } from "../api";
import type { FillHoursBatchChange } from "../bindings/FillHoursBatchChange";
import type { FillHoursEntry } from "../bindings/FillHoursEntry";
import type { FillHoursPrompt } from "../bindings/FillHoursPrompt";
import { useToast } from "../components/toast-context";
import type { Refusal } from "../dialogs/FillHoursDialog";
import { Deferred } from "./Deferred";
import { lazyNamed } from "./lazyLoad";
import { messageOf, useUndoable } from "./useUndoable";
import { t } from "../i18n/t";

const FillHoursDialog = lazyNamed(() => import("../dialogs/FillHoursDialog"), "FillHoursDialog");

/**
 * Asks about finished games with no hours, all in one grid, and writes the answers in one go. `onSettled` gets the games that are
 * answered (saved or never asked about again); the ones Moth refused stay in `prompts` with their reason.
 */
export function FillHoursAsk({ prompts, onSettled, onLater }: { prompts: ReadonlyArray<FillHoursPrompt>; onSettled: (appids: string[]) => void; onLater: () => void }) {
  const api = useApi();
  const toast = useToast();
  const undoable = useUndoable();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refused, setRefused] = useState<Record<string, Refusal>>({});

  const save = useCallback(
    async (entries: FillHoursEntry[]) => {
      setBusy(true);
      setError(null);
      const out: { result: FillHoursBatchChange | null; failure: string | null } = { result: null, failure: null };
      await undoable(() =>
        api.answerFillHoursBatch(entries).then(
          (r) => {
            out.result = r;
            return r.change;
          },
          (e: unknown) => {
            out.failure = messageOf(e);
            return null;
          },
        ),
      );
      setBusy(false);
      if (out.failure !== null) setError(out.failure);
      if (!out.result) return;
      const left = new Set(out.result.refused.map((r) => r.appid));
      setRefused(Object.fromEntries(out.result.refused.map((r) => [r.appid, { message: r.message }])));
      const done = entries.filter((e) => !left.has(e.appid)).map((e) => e.appid);
      if (done.length > 0) onSettled(done);
    },
    [api, undoable, onSettled],
  );

  const never = useCallback(
    (appid: string) => {
      const name = prompts.find((p) => p.appid === appid)?.name ?? t("that game");
      setBusy(true);
      api.dismissFillHours(appid).then(
        () => {
          toast(t("Okay, Moth won't ask about {} again.", name));
          onSettled([appid]);
        },
        (e: unknown) => toast(messageOf(e)),
      ).finally(() => setBusy(false));
    },
    [api, prompts, toast, onSettled],
  );

  return (
    <Deferred>
      <FillHoursDialog prompts={prompts} busy={busy} error={error} refused={refused} onSave={(e) => void save(e)} onNever={never} onLater={onLater} />
    </Deferred>
  );
}
