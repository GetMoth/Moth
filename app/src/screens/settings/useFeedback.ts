import { useApi } from "../../api";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";

/** Send a report opens the one dialog with its preview; Request a feature opens GitHub straight away. */
export function useFeedback() {
  const api = useApi();
  const toast = useToast();
  const { openDialog } = useShell();
  return (id: string) => {
    if (id === "send") openDialog({ kind: "send-report" });
    else void api.openFeatureRequest().catch((e: unknown) => toast(messageOf(e)));
  };
}
