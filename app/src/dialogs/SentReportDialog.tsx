import { useEffect, useState } from "react";
import { useApi } from "../api";
import type { SentPreview } from "../bindings/SentPreview";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { LAYER_RANK } from "../pad/promptRegistry";
import { promptsFor } from "../pad/prompts";
import { usePadAction } from "../pad/usePadAction";
import { usePrompts } from "../pad/usePrompts";
import { useToast } from "../components/toast-context";
import { messageOf } from "../shell/useUndoable";
import { ReportSections } from "./ReportSections";

/** A report that already went, opened from the history: the stored scrubbed copy, read-only, with no Send button. */
export function SentReportDialog({ id, onClose }: { id: string; onClose: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [view, setView] = useState<SentPreview | null>(null);
  useEffect(() => {
    let live = true;
    api.getSentReportPreview(id).then(
      (v) => live && setView(v),
      (e: unknown) => {
        if (!live) return;
        toast(messageOf(e));
        onClose();
      },
    );
    return () => {
      live = false;
    };
  }, [api, id, toast, onClose]);
  const save = () => void api.saveSentReportToFile(id).then((said) => said && toast(said), (e: unknown) => toast(messageOf(e)));
  usePrompts("sent-report", promptsFor("sent-report"), LAYER_RANK + 1);
  usePadAction("pad-y", () => (view ? (save(), true) : false), { overLayers: true });
  if (!view) return null;
  return (
    <Dialog
      title={view.title}
      onClose={onClose}
      className="rp-dialog"
      closeLabel={view.preview.close_cta}
      actions={
        <Button variant="secondary" icon="floppy-disk" onClick={save}>
          {view.preview.save_cta}
        </Button>
      }
    >
      <div className="rp-body" data-stick-focus="1">
        <p className="rp-about" data-testid="sent-line">
          {view.line}
        </p>
        <p className="rp-intro">{view.note}</p>
        <ReportSections sections={view.preview.sections} />
      </div>
    </Dialog>
  );
}
