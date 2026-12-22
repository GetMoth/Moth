import { useContext, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { DataSection as DataView } from "../../bindings/DataSection";
import type { ImportKind } from "../../bindings/ImportKind";
import type { ImportReport as Report } from "../../bindings/ImportReport";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { ShellContext } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { ImportReport } from "../settings/ImportReport";
import { t } from "../../i18n/t";

/** Optional file-import entry on the FirstRun Stores screen (Playnite, RAWG, Infinite Backlog, CSV, Moth backup, Linux launchers). */
export function FileImportRow({ onChanged }: { onChanged: () => void }) {
  const api = useApi();
  const toast = useToast();
  const shell = useContext(ShellContext);
  const bumpRevision = () => shell?.bumpRevision();
  const [data, setData] = useState<DataView | null>(null);
  const [open, setOpen] = useState(false);
  const [working, setWorking] = useState<ImportKind | null>(null);
  const [summary, setSummary] = useState<Report | null>(null);
  const [undoToken, setUndoToken] = useState<string | null>(null);
  const [importError, setImportError] = useState<{ kind: ImportKind; message: string } | null>(null);
  const undoingRef = useRef(false);

  useEffect(() => {
    let live = true;
    api.getSettingsView().then(
      (v) => {
        if (live) setData(v.data);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api]);

  if (!data) return null;

  const busy = working !== null;
  const fail = (e: unknown) => toast(messageOf(e));
  const undoImport = (token: string) => {
    if (undoingRef.current) return;
    undoingRef.current = true;
    void api
      .undo(token)
      .then(() => {
        setUndoToken((cur) => {
          if (cur === token) {
            setSummary(null);
            return null;
          }
          return cur;
        });
        bumpRevision();
        onChanged();
      }, fail)
      .finally(() => {
        undoingRef.current = false;
      });
  };

  const doImport = async (kind: ImportKind, pick = false) => {
    if (busy) return;
    setWorking(kind);
    try {
      setImportError(null);
      const out = pick ? await api.importFile(kind, true) : await api.importFile(kind);
      if (!out.imported || !out.report) return;
      setSummary(out.report);
      setUndoToken(out.undo ?? null);
      bumpRevision();
      onChanged();
      const token = out.undo;
      const undo = token ? () => undoImport(token) : undefined;
      if (out.toast) toast(out.toast, undo ? { undo } : undefined);
    } catch (e) {
      setSummary(null);
      setUndoToken(null);
      if (kind !== "csv" && kind !== "moth_json") setImportError({ kind, message: messageOf(e) });
      else fail(e);
    } finally {
      setWorking(null);
    }
  };

  return (
    <div className="fr-prices" data-testid="file-import-row">
      <span className="fr-tile-logo">
        <Icon name={data.import.icon} size={20} />
      </span>
      <span className="fr-source-text">
        <span className="fr-tile-name">{data.import.label}</span>
        <span className="fr-store-reads">{data.import.sub}</span>
      </span>
      <Button variant="secondary" size="sm" onClick={() => setOpen(true)}>
        {t("Choose")}
      </Button>
      {open && (
        <Dialog title={data.import.label} closeLabel={t("Close")} onClose={() => setOpen(false)}>
          <div className="dg-stack">
            <p className="st-row-sub">{data.import.sub}</p>
            <div className="st-import-kinds">
              {data.import_choices.map((c) => (
                <Button key={c.kind} size="sm" disabled={busy} aria-busy={working === c.kind} onClick={() => void doImport(c.kind)}>
                  {c.label}
                </Button>
              ))}
            </div>
            <p className={busy ? "st-note" : "m-sr-only"} role="status">
              {busy ? t("Importing…") : ""}
            </p>
            {data.import_help.map((help) => (
              <details key={help.kind} className="st-help">
                <summary>{help.title}</summary>
                <ol>
                  {help.steps.map((line) => (
                    <li key={line}>{line}</li>
                  ))}
                </ol>
              </details>
            ))}
            {importError && (
              <div className="st-report st-report-state" role="alert" aria-label={t("Import problem")}>
                <h3>{t("That file couldn't be imported")}</h3>
                <p>{importError.message}</p>
                <span className="st-report-acts">
                  <Button variant="secondary" size="sm" disabled={busy} onClick={() => void doImport(importError.kind, true)}>
                    {t("Pick another file")}
                  </Button>
                  <Button variant="ghost" size="sm" onClick={() => setImportError(null)}>
                    {t("Dismiss")}
                  </Button>
                </span>
              </div>
            )}
            {summary && (
              <ImportReport
                report={summary}
                onChanged={() => {
                  bumpRevision();
                  onChanged();
                }}
                onUndo={undoToken ? () => undoImport(undoToken) : undefined}
                onDone={() => setSummary(null)}
              />
            )}
          </div>
        </Dialog>
      )}
    </div>
  );
}
