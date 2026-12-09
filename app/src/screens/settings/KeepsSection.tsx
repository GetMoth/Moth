import { forgetViews } from "../../shell/viewCache";
import { useRef, useState } from "react";
import { useApi } from "../../api";
import type { DeleteResult } from "../../bindings/DeleteResult";
import type { KeepsSection as KeepsView } from "../../bindings/KeepsSection";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { useTvKeyboard } from "../../pad/useTvKeyboard";
import { messageOf } from "../../shell/useUndoable";
import { Section } from "./Section";
import { t } from "../../i18n/t";

function Done({ result, onRestart }: { result: DeleteResult; onRestart: () => void }) {
  return (
    <div className="st-del-done" role="status">
      <p>{result.done.message}</p>
      {result.left_alone.length > 0 && (
        <>
          <p>{result.done.left_alone_lead}</p>
          <ul aria-label={t("Left alone")}>
            {result.left_alone.map((n) => (
              <li key={n}>{n}</li>
            ))}
          </ul>
        </>
      )}
      {result.keychain_left.length > 0 && (
        <>
          <p>{result.done.keychain_left_lead}</p>
          <ul aria-label={t("Left in the keyring")}>
            {result.keychain_left.map((n) => (
              <li key={n}>{n}</li>
            ))}
          </ul>
        </>
      )}
      <Button variant="primary" onClick={onRestart}>
        {result.done.restart_label}
      </Button>
    </div>
  );
}

export function DeleteDialog({ view, onClose }: { view: KeepsView; onClose: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [typed, setTyped] = useState("");
  const confirmField = useRef<HTMLInputElement>(null);
  const [result, setResult] = useState<DeleteResult | null>(null);
  const [busy, setBusy] = useState(false);
  const d = view.dialog;
  const kb = useTvKeyboard(confirmField, d.confirm_label);
  const fail = (e: unknown) => toast(messageOf(e));

  const [saving, setSaving] = useState(false);
  const backup = () => {
    setSaving(true);
    return api
      .exportFile("backup")
      .then((out) => out.toast && toast(out.toast), fail)
      .finally(() => setSaving(false));
  };
  const go = () => {
    setBusy(true);
    api.deleteAllData(typed).then((r) => { forgetViews(api); setResult(r); }, fail).finally(() => setBusy(false));
  };

  return (
    <Dialog title={d.title} top={<span className="st-del-icon"><Icon name="trash" /></span>} alert onClose={result || busy ? () => undefined : onClose} dismissOnBackdrop={!result && !busy} className="st-del-dialog" actions={result ? undefined : <><Button variant="ghost" disabled={busy} onClick={onClose}>{d.cancel}</Button><Button className="st-del-go" disabled={typed !== d.confirm_word || busy} onClick={go}>{d.go}</Button></>}>
      {result ? (
        <Done result={result} onRestart={() => void api.restartApp().catch(fail)} />
      ) : (
        <div className="st-del-body">
          <p>{d.body}</p>
          <Button variant="ghost" icon="download-simple" disabled={saving} aria-busy={saving} onClick={() => void backup()} style={{ alignSelf: "flex-start" }}>
            {d.backup_link}
          </Button>
          <div className="field m-field">
            <label htmlFor="del-confirm">{d.confirm_label}</label>
            <input id="del-confirm" ref={confirmField} className="input" value={typed} autoComplete="off" onChange={(e) => setTyped(e.target.value)} {...kb.props} />
            {kb.dialog}
          </div>
        </div>
      )}
    </Dialog>
  );
}

export function Keeps({ section }: { section: KeepsView }) {
  const [open, setOpen] = useState(false);
  return (
    <Section head={section.head}>
      <div className="st-keeps">
        {section.rows.map((r) => (
          <div key={r.title} className="st-keep">
            <Icon name={r.icon} size={18} />
            <span className="st-row-text">
              <span className="st-row-label">{r.title}</span>
              <span className="st-row-sub">{r.sub}</span>
            </span>
          </div>
        ))}
      </div>
      <div className="st-delete">
        <span className="st-row-text">
          <span className="st-row-label">{section.delete.title}</span>
          <span className="st-row-sub">{section.delete.sub}</span>
        </span>
        <Button variant="ghost" className="st-del-btn" onClick={() => setOpen(true)}>
          {section.delete.cta}
        </Button>
      </div>
      {open && <DeleteDialog view={section} onClose={() => setOpen(false)} />}
    </Section>
  );
}
