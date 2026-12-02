import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import type { LauncherRow } from "../../bindings/LauncherRow";
import type { LaunchersChange } from "../../bindings/LaunchersChange";
import type { LaunchersView } from "../../bindings/LaunchersView";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Switch } from "../../components/Switch";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";

/** Settings → Stores: "Launchers on this computer" (Phase 14a2). Every word comes from Rust. */
export function LauncherRows() {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision } = useShell();
  const [view, setView] = useState<LaunchersView | null>(null);
  const [showOther, setShowOther] = useState(false);

  const load = useCallback(() => {
    api.getLaunchers().then(setView, (e: unknown) => toast(messageOf(e)));
  }, [api, toast]);
  useEffect(load, [load]);

  const apply = (run: () => Promise<LaunchersChange>) => {
    run().then(
      (change) => {
        setView(change.view);
        const token = change.undo;
        if (change.toast) toast(change.toast, token ? { undo: () => void api.undo(token).then(() => (load(), bumpRevision()), (e: unknown) => toast(messageOf(e))) } : undefined);
      },
      (e: unknown) => toast(messageOf(e)),
    );
  };

  if (!view) return null;
  const found = view.other ? view.rows.filter((r) => r.found) : view.rows;
  const missing = view.other ? view.rows.filter((r) => !r.found) : [];
  const row = (r: LauncherRow) => (
    <div key={r.id} className="st-row st-launcher" data-testid={`launcher-${r.id}`}>
      <span className="st-tile st-tile-letter" data-on={r.found && r.on}>
        {r.name.charAt(0)}
      </span>
      <span className="st-row-text">
        <span className="st-row-label">{r.name}</span>
        <span className="st-row-sub">{r.status}</span>
        {r.chosen && (
          <span className="st-row-sub st-launcher-folder" title={r.chosen}>
            {r.chosen}{" "}
            <Button size="xs" variant="ghost" onClick={() => apply(() => api.forgetLauncherFolder(r.id))}>
              {r.forget_label}
            </Button>
          </span>
        )}
      </span>
      <Button size="sm" variant="ghost" icon="folder-open" onClick={() => apply(() => api.chooseLauncherFolder(r.id))}>
        {r.choose_label}
      </Button>
      {r.found && <Switch label={r.use_label} checked={r.on} onChange={(on) => apply(() => api.setLauncherUse(r.id, on))} />}
    </div>
  );

  return (
    <div className="st-launchers" aria-label={view.title} role="group">
      <div className="st-launchers-head">
        <span className="st-row-label">{view.title}</span>
        <span className="st-row-sub">{view.sub}</span>
      </div>
      {found.map(row)}
      {view.other && (
        <div className="st-row st-launcher">
          <span className="st-tile st-tile-letter" data-on="false">
            <Icon name="game-controller" size={18} />
          </span>
          <span className="st-row-text">
            <span className="st-row-label">{view.other.title}</span>
            <span className="st-row-sub">
              {view.other.names}. {view.other.sub}
            </span>
          </span>
          <Button size="sm" variant="ghost" aria-label={`${showOther ? view.other.hide : view.other.show} ${view.other.title.toLowerCase()}`} aria-expanded={showOther} aria-controls="st-launchers-other" onClick={() => setShowOther((v) => !v)}>
            {showOther ? view.other.hide : view.other.show}
          </Button>
        </div>
      )}
      {showOther && missing.length > 0 && (
        <div id="st-launchers-other" className="st-byhand-list">
          {missing.map(row)}
        </div>
      )}
    </div>
  );
}
