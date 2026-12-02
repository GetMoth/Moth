import { useToastOffer, useToastUndo } from "../components/toast-context";
import { usePadAction } from "./usePadAction";
import { usePromptPatch } from "./usePromptPatch";
import { t } from "../i18n/t";

/** View undoes the toast that is showing; with none it falls through to the Needs-you inbox. While a toast shows, the bar says so (and names X when the toast offers an action). */
export function useUndoOnView() {
  const undo = useToastUndo();
  const offer = useToastOffer();
  usePadAction("pad-view", () => undo(), { overLayers: true, first: true });
  usePromptPatch("toast-view", "view", t("Undo"), offer.undo, true);
  usePromptPatch("toast-x", "x", offer.action ?? "", offer.action !== null, true);
}
