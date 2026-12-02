import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import type { InstalledView } from "../../bindings/InstalledView";
import { Button } from "../../components/Button";
import { useToast } from "../../components/toast-context";
import { messageOf } from "../../shell/useUndoable";

/** Settings -> Tracking: the installed-games row and the game folders. Every word comes from Rust. */
export function InstalledRows() {
  const api = useApi();
  const toast = useToast();
  const [view, setView] = useState<InstalledView | null>(null);
  const [scanning, setScanning] = useState(false);

  const load = useCallback(() => {
    api.getGameFolders().then(setView, (e: unknown) => toast(messageOf(e)));
  }, [api, toast]);

  useEffect(() => {
    load();
    return api.onInstalledChanged(load);
  }, [api, load]);

  const scan = () => {
    setScanning(true);
    api
      .scanInstalled()
      .then((summary) => toast(summary.line))
      .catch((e: unknown) => toast(messageOf(e)))
      .finally(() => {
        setScanning(false);
        load();
      });
  };

  const folderAction = (run: () => ReturnType<typeof api.addGameFolder>) => {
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
    <>
      <div className="st-row" data-testid="installed-row">
        <span className="st-row-text">
          <span className="st-row-label">{view.label}</span>
          <span className="st-row-sub">{view.sub}</span>
          <span className="st-row-sub" data-testid="installed-status">
            {view.status}
          </span>
        </span>
        <Button size="sm" variant="secondary" icon="arrows-clockwise" disabled={scanning} onClick={scan}>
          {scanning ? view.scanning_label : view.scan_label}
        </Button>
      </div>
      <div className="st-row" data-testid="game-folders-row">
        <span className="st-row-text">
          <span className="st-row-label">{view.folders_label}</span>
          <span className="st-row-sub">{view.folders_sub}</span>
          {view.folders.length === 0 && <span className="st-row-sub">{view.empty_folders}</span>}
          {view.folders.length > 0 && (
            <ul className="st-folders" aria-label={view.folders_label}>
              {view.folders.map((f) => (
                <li key={f.path} className="st-folder">
                  <span className="st-folder-name" title={f.path}>
                    {f.label}
                    <span className="st-row-sub"> {f.path}</span>
                  </span>
                  <Button size="xs" variant="ghost" aria-label={`${f.remove_label} ${f.label}`} onClick={() => folderAction(() => api.removeGameFolder(f.path))}>
                    {f.remove_label}
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </span>
        <Button size="sm" variant="secondary" icon="folder-plus" onClick={() => folderAction(() => api.addGameFolder())}>
          {view.add_label}
        </Button>
      </div>
    </>
  );
}
