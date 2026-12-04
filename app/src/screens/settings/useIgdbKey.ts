import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import { useToast } from "../../components/toast-context";
import { t } from "../../i18n/t";
import { messageOf } from "../../shell/useUndoable";

export type IgdbSaved = { kind: "loading" } | { kind: "yes" } | { kind: "no" } | { kind: "error"; message: string };

/** Whether an IGDB key is saved, and saving one: Settings › Prices & covers › IGDB and the "Add an IGDB key" dialog share it. */
export function useIgdbKey() {
  const api = useApi();
  const toast = useToast();
  const [saved, setSaved] = useState<IgdbSaved>({ kind: "loading" });
  const refresh = useCallback(() => {
    api.getIgdbKeySaved().then(
      (yes) => setSaved({ kind: yes ? "yes" : "no" }),
      (e: unknown) => setSaved({ kind: "error", message: messageOf(e) }),
    );
  }, [api]);
  useEffect(refresh, [refresh]);
  const save = useCallback(
    (clientId: string, secret: string) =>
      api.setIgdbKey(clientId.trim(), secret.trim()).then(() => {
        toast(t("IGDB key saved"));
        refresh();
      }),
    [api, toast, refresh],
  );
  return { saved, refresh, save };
}
