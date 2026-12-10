import { useState } from "react";
import { useApi } from "../../api";
import type { DataRow } from "../../bindings/DataRow";
import type { DataSection as DataView } from "../../bindings/DataSection";
import type { ExportKind } from "../../bindings/ExportKind";
import type { ImportKind } from "../../bindings/ImportKind";
import type { ImportReport as Report } from "../../bindings/ImportReport";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { useOverlays } from "../../shell/overlayContext";
import { useShell } from "../../shell/context";
import { messageOf } from "../../shell/useUndoable";
import { ImportReport } from "./ImportReport";
import { RememberedChoicesList } from "./RememberedChoicesList";
import { Section } from "./Section";
import { t } from "../../i18n/t";

const EXPORT: Record<string, ExportKind> = { export_full: "backup", export_sessions: "sessions", export_library: "library" };

function ExportButton({ row, busy, working, onGo }: { row: DataRow; busy: boolean; working: boolean; onGo: () => void }) {
  return (
    <button type="button" className="st-export" disabled={busy} aria-busy={working} onClick={onGo}>
      <span>
        <Icon name={row.icon} size={18} />
        {row.label}
      </span>
      <span>{row.sub}</span>
    </button>
  );
}

function ImportRow({ row, choices, busy, working, onPick }: { row: DataRow; choices: DataView["import_choices"]; busy: boolean; working: string | null; onPick: (kind: ImportKind) => void }) {
  return (
    <div className="st-import">
      <Icon name={row.icon} size={20} />
      <span className="st-row-text">
        <span className="st-row-label">{row.label}</span>
        <span className="st-row-sub">{row.sub}</span>
      </span>
      <span className="st-import-kinds">
        {choices.map((c) => (
          <Button key={c.kind} size="sm" disabled={busy} aria-busy={working === c.kind} onClick={() => onPick(c.kind)}>
            {c.label}
          </Button>
        ))}
      </span>
    </div>
  );
}

export function Data({ section, onReplay, onChanged }: { section: DataView; onReplay: () => void; onChanged: () => void }) {
  const api = useApi();
  const toast = useToast();
  const { bumpRevision } = useShell();
  const overlays = useOverlays();
  const [summary, setSummary] = useState<Report | null>(null);
  const [undoToken, setUndoToken] = useState<string | null>(null);
  const [importError, setImportError] = useState<{ kind: ImportKind; message: string } | null>(null);
  const fail = (e: unknown) => toast(messageOf(e));
  const [working, setWorking] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const busy = working !== null;

  const undoImport = (token: string) => void api.undo(token).then(() => { setSummary(null); setUndoToken(null); bumpRevision(); onChanged(); }, fail);

  const doExport = (id: string) => {
    const kind = EXPORT[id];
    if (!kind || busy) return;
    setWorking(id);
    api
      .exportFile(kind)
      .then((out) => out.toast && toast(out.toast), fail)
      .finally(() => setWorking(null));
  };
  const doImport = async (kind: ImportKind, pick = false) => {
    if (busy) return;
    setWorking(kind);
    setImporting(true);
    try {
      setImportError(null);
      const out = pick ? await api.importFile(kind, true) : await api.importFile(kind);
      if (!out.imported || !out.report) return;
      setSummary(out.report);
      setUndoToken(out.undo ?? null);
      bumpRevision();
      onChanged();
      const token = out.undo;
      const undo = token && (() => undoImport(token));
      if (out.toast) toast(out.toast, undo ? { undo } : undefined);
    } catch (e) {
      if (kind !== "csv" && kind !== "moth_json") setImportError({ kind, message: messageOf(e) });
      else fail(e);
    } finally {
      setWorking(null);
      setImporting(false);
    }
  };
  const link = (id: string) => (id === "support" ? overlays.openSupport() : onReplay());

  return (
    <Section head={section.head}>
      <div className="st-exports">
        {section.exports.map((r) => (
          <ExportButton key={r.id} row={r} busy={busy} working={working === r.id} onGo={() => doExport(r.id)} />
        ))}
      </div>
      <ImportRow row={section.import} choices={section.import_choices} busy={busy} working={working} onPick={(k) => void doImport(k)} />
      <p className={importing ? "st-note" : "m-sr-only"} role="status" data-row="importing">
        {importing ? t("Importing…") : ""}
      </p>
      {section.import_help.map((help) => (
        <details key={help.kind} className="st-help" data-row={`${help.kind}-help`}>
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
            <Button variant="secondary" size="sm" disabled={busy} onClick={() => void doImport(importError.kind, true)}>{t("Pick another file")}</Button>
            <Button variant="ghost" size="sm" onClick={() => setImportError(null)}>{t("Dismiss")}</Button>
          </span>
        </div>
      )}
      {summary && <ImportReport report={summary} onChanged={bumpRevision} onUndo={undoToken ? () => undoImport(undoToken) : undefined} onDone={() => setSummary(null)} />}
      <p className="st-note" data-row="backups">
        {section.backups_note}
      </p>
      <RememberedChoicesList />
      <div className="st-links">
        {section.links.map((l) => (
          <Button key={l.id} variant="ghost" icon={l.icon} data-link={l.id} onClick={() => link(l.id)}>
            {l.label}
          </Button>
        ))}
      </div>
    </Section>
  );
}
