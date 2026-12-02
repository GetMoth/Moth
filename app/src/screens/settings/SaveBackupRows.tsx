import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import type { SaveBackupSettings } from "../../bindings/SaveBackupSettings";
import type { SaveBackupSettingsChange } from "../../bindings/SaveBackupSettingsChange";
import { Button } from "../../components/Button";
import { Switch } from "../../components/Switch";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";
import { DeviceChip } from "./DeviceChip";

/** Settings → Tracking, "Save backups" (G7): where Ludusavi is, picking it by hand, and "Back up saves
 *  after playing". Without Ludusavi, a link to its page and no switch. Every word comes from Rust. */
export function SaveBackupRows() {
  const api = useApi();
  const toast = useToast();
  const [view, setView] = useState<SaveBackupSettings | null>(null);

  const load = useCallback(() => {
    api.getSaveBackupSettings().then(setView, () => setView(null));
  }, [api]);
  useEffect(load, [load]);

  const apply = (run: () => Promise<SaveBackupSettingsChange>) => {
    run().then(
      (change) => {
        setView(change.view);
        if (change.toast) toast(change.toast);
      },
      (e: unknown) => toast(messageOf(e)),
    );
  };

  if (!view) return null;
  return (
    <div className="st-launchers" aria-label={view.title} role="group" data-testid="save-backups">
      <div className="st-launchers-head">
        <span className="st-row-label">{view.title}</span>
        <span className="st-row-sub">{view.sub}</span>
      </div>
      <div className="st-row st-launcher">
        <span className="st-row-text">
          <span className="st-row-sub" role="status">
            {view.status}
          </span>
          {view.chosen && (
            <span className="st-row-sub st-launcher-folder" title={view.chosen}>
              {view.chosen}{" "}
              <Button size="xs" variant="ghost" onClick={() => apply(() => api.forgetLudusavi())}>
                {view.forget_label}
              </Button>
            </span>
          )}
        </span>
        {view.page_label && (
          <Button size="sm" variant="ghost" icon="arrow-square-out" onClick={() => void api.openLudusaviPage().catch((e: unknown) => toast(messageOf(e)))}>
            {view.page_label}
          </Button>
        )}
        <Button size="sm" variant="ghost" icon="folder-open" onClick={() => apply(() => api.chooseLudusavi())}>
          {view.choose_label}
        </Button>
      </div>
      {view.found && (
        <div className="st-row" data-option="backup_saves" data-kind="switch">
          <span className="st-row-text">
            <span className="st-row-head">
              <span className="st-row-label">{view.switch_label}</span>
              <DeviceChip />
            </span>
            <span className="st-row-sub">{view.switch_sub}</span>
          </span>
          <Switch checked={view.on} label={view.switch_label} onChange={(on) => apply(() => api.setSaveBackups(on))} />
        </div>
      )}
    </div>
  );
}
