import { useCallback, useEffect, useRef, useState } from "react";
import { useApi } from "../api";
import type { SavedRewind } from "../bindings/SavedRewind";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { LoadFailed } from "../components/LoadFailed";
import { useShell } from "../shell/context";
import { useSingleFlight } from "../shell/useSingleFlight";
import { messageOf, useUndoable } from "../shell/useUndoable";
import { t, tp } from "../i18n/t";

export function RewindsDialog({ onClose }: { onClose: () => void }) {
  const api = useApi();
  const shell = useShell();
  const undoable = useUndoable();
  const { revision } = shell;
  const [rows, setRows] = useState<SavedRewind[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const seq = useRef(0);
  const load = useCallback(() => {
    const id = ++seq.current;
    return api.listSavedRewinds().then(
      (r) => {
        if (id !== seq.current) return;
        setRows(r);
        setError(null);
      },
      (e: unknown) => id === seq.current && setError(messageOf(e)),
    );
  }, [api]);
  useEffect(() => {
    void load();
  }, [load, revision]);

  const play = (r: SavedRewind) => {
    onClose();
    shell.openRewind(r.scope);
  };
  const { once } = useSingleFlight();
  const rebuild = (r: SavedRewind) =>
    once(() => undoable(() => api.rebuildRewind(r.scope)));

  return (
    <Dialog title={t("Monthly recaps")} kicker={t("Saved on this device")} onClose={onClose} closeLabel={t("Close")} className="rw-list-dialog" actions={<Button variant="secondary" onClick={onClose}>{t("Close")}</Button>}>
      {error && <LoadFailed message={error} onRetry={() => {
          setError(null);
          void load();
        }} />}
      {rows === null ? null : rows.length === 0 ? (
        <p className="rw-list-empty">{t("The first monthly recap appears when a month ends.")}</p>
      ) : (
        <ul className="rw-list">
          {rows.map((r) => (
            <li key={r.label} className="rw-list-row">
              <div className="rw-list-what">
                <span className="rw-list-label">{r.label}</span>
                <span className="rw-list-sub">
                  {r.hours_label} · {tp(r.games, "{} game", "{} games")}
                </span>
              </div>
              <Button variant="primary" onClick={() => play(r)}>{r.action_label}</Button>
              <Button variant="secondary" onClick={() => void rebuild(r)}>{t("Rebuild")}</Button>
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}
