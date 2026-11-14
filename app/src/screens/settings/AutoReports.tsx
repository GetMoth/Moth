import { useApi } from "../../api";
import type { AutoReportsView } from "../../bindings/AutoReportsView";
import { Button } from "../../components/Button";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";

/** The last reports sent (20 at most), newest first. A row opens that report read-only; the chip shows only for automatic ones. */
export function AutoReports({ view, onChanged }: { view: AutoReportsView; onChanged: () => void }) {
  const api = useApi();
  const toast = useToast();
  const { openDialog } = useShell();
  const clear = () => void api.clearReportHistory().then(onChanged, (e: unknown) => toast(messageOf(e)));
  return (
    <div className="st-row st-sent" data-row="sent-reports">
      <span className="st-row-text">
        <span className="st-row-label">{view.history_label}</span>
        {view.history.length === 0 && <span className="st-row-sub">{view.history_empty}</span>}
        <ul className="st-sent-list">
          {view.history.map((h) => (
            <li key={h.id} className="st-sent-row" data-sent={h.id}>
              <button type="button" className="st-sent-open" disabled={!h.can_open} onClick={() => openDialog({ kind: "sent-report", id: h.id })}>
                <span className="st-sent-date">{h.date}</span>
                <span className="st-sent-title">{h.title}</span>
                {h.automatic_chip && <span className="st-sent-chip">{h.automatic_chip}</span>}
                <span className="st-row-sub">{h.summary}</span>
              </button>
            </li>
          ))}
        </ul>
      </span>
      {view.history.length > 0 && (
        <Button size="sm" variant="ghost" onClick={clear}>
          {view.clear_cta}
        </Button>
      )}
    </div>
  );
}
