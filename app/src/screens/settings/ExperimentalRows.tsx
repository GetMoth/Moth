import { useEffect, useRef, useState, type CSSProperties, type FormEvent } from "react";
import { useApi } from "../../api";
import type { ConnectCopy } from "../../bindings/ConnectCopy";
import type { ConnectorRow } from "../../bindings/ConnectorRow";
import type { ExperimentalChange } from "../../bindings/ExperimentalChange";
import { brandColor, brandIdOf } from "../../brand/brands";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { Switch } from "../../components/Switch";
import { useToast } from "../../components/toast-context";
import { ConfirmDialog } from "./ConfirmDialog";
import { ConnectorLineView } from "./ConnectorLine";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";
import type { Experimental } from "./useExperimental";

const NOT_CONNECTED = "var(--k-6d6786, #6d6786)";

type ConnectProps = { id: string; onClose: () => void; onConnected: (change: ExperimentalChange) => void };

/** The connect dialog (Phase 15b): the warning first, then the steps, the field, and an "I understand" box Connect waits on. */
export function ExperimentalConnectDialog({ id, onClose, onConnected }: ConnectProps) {
  const api = useApi();
  const [copy, setCopy] = useState<ConnectCopy | null>(null);
  const [pasted, setPasted] = useState("");
  const [agreed, setAgreed] = useState(false);
  const toast = useToast();
  const closeRef = useRef(onClose);
  useEffect(() => {
    closeRef.current = onClose;
  });
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    api.getConnectCopy(id).then(
      (c) => live && setCopy(c),
      (e: unknown) => {
        if (!live) return;
        toast(messageOf(e));
        closeRef.current();
      },
    );
    return () => {
      live = false;
    };
  }, [api, id, toast]);

  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => void (mounted.current = false);
  }, []);

  const open = () => {
    const run = id === "nintendo" ? api.startNintendoLogin() : api.openConnectorPage(id);
    run.catch((e: unknown) => setError(messageOf(e)));
  };

  /** Xbox's Microsoft sign-in comes back to Moth by itself: nothing to paste, nothing to open first. */
  const pastes = copy !== null && copy.field_label !== "";

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!agreed || (pastes && !pasted.trim())) return;
    setBusy(true);
    setError(null);
    api.connectExperimental(id, pasted.trim()).then(
      (change) => {
        onConnected(change);
        if (mounted.current) onClose();
      },
      (err: unknown) => {
        setError(messageOf(err));
        setBusy(false);
      },
    );
  };

  if (!copy) return null;
  return (
    <Dialog title={copy.title} closeLabel={t("Close")} onClose={onClose} className="st-steam st-exp-dialog" dismissOnBackdrop={false}>
      <form className="st-steam-form" onSubmit={submit}>
        <span className="m-unofficial">{copy.tag}</span>
        <ul className="st-exp-warnings" aria-label={t("Before you connect")}>
          {copy.warnings.map((w) => (
            <li key={w}>
              <Icon name="warning" size={16} />
              <span>{w}</span>
            </li>
          ))}
        </ul>
        {copy.requirement && <p className="st-exp-requirement">{copy.requirement}</p>}
        <ol className="st-exp-steps">
          {copy.steps.map((s) => (
            <li key={s}>{s}</li>
          ))}
        </ol>
        {copy.open_label && (
          <div>
            <Button size="sm" variant="secondary" icon="arrow-square-out" onClick={open}>
              {copy.open_label}
            </Button>
          </div>
        )}
        {pastes && <Input label={copy.field_label} placeholder={copy.field_placeholder} value={pasted} autoComplete="off" spellCheck={false} onChange={(e) => setPasted(e.target.value)} />}
        <label className="st-exp-agree">
          <input type="checkbox" checked={agreed} onChange={(e) => setAgreed(e.target.checked)} />
          <span>{copy.agree_label}</span>
        </label>
        {error && (
          <span role="alert" className="au-error">
            <Icon name="warning-circle" />
            {error}
          </span>
        )}
        <div className="dialog-actions">
          <Button variant="ghost" onClick={onClose}>
            {copy.cancel_label}
          </Button>
          <Button variant="primary" type="submit" disabled={busy || !agreed || (pastes && !pasted.trim())} aria-busy={busy}>
            {copy.connect_label}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** One experimental store, listed with the others and colored by its brand once connected. */
export function ExperimentalRow({ exp, row: r, lit }: { exp: Experimental; row: ConnectorRow; lit: boolean }) {
  const brand = r.id === "xboxlive" ? "xbox" : r.id;
  const [leaving, setLeaving] = useState<ConnectorRow["actions"][number] | null>(null);
  return (
    <div className="st-row st-store" data-connected={r.connected} data-store-id={r.id} data-testid={`experimental-${r.id}`} style={{ "--brand": brandColor(brand) } as CSSProperties}>
      <BrandLogo id={brandIdOf(brand) ? brand : r.name} size={20} tile={36} color={r.connected ? undefined : NOT_CONNECTED} className="st-brand" />
      <span className="st-row-text">
        <span className="st-row-head">
          <span className="st-row-label">{r.name}</span>
          <span className="m-unofficial">{r.tag}</span>
        </span>
        <ConnectorLineView line={r.line} lit={lit} disabled={exp.busy.has(r.id)} onAction={(k) => exp.onLine(r, k)} onSyncNow={() => exp.sync(r.id)} />
      </span>
      {r.actions.filter((b) => b.kind !== "sync").map((b) => (
        <Button key={b.kind} size="sm" variant={b.kind === "connect" || b.kind === "turn_on" ? "secondary" : "ghost"} className={b.kind === "disconnect" ? "btn-danger" : undefined} disabled={exp.busy.has(r.id)} onClick={() => (b.kind === "disconnect" ? setLeaving(b) : exp.act(r, b))}>
          {b.label}
        </Button>
      ))}
      {leaving && (
        <ConfirmDialog title={t("Disconnect {}?", r.name)} confirm={t("Disconnect")} onClose={() => setLeaving(null)} onConfirm={() => exp.act(r, leaving)}>
          <p>{t("Your library and recorded sessions stay.")}</p>
        </ConfirmDialog>
      )}
    </div>
  );
}

/** The switch for all of them, at the end of the store list, and the connect dialog. */
export function ExperimentalSwitch({ exp }: { exp: Experimental }) {
  const view = exp.view;
  if (!view) return null;
  return (
    <div className="st-launchers st-experimental" aria-label={view.title} role="group">
      <div className="st-row">
        <span className="st-row-text">
          <span className="st-row-label">{view.switch_label}</span>
          <span className="st-row-sub">{view.switch_sub}</span>
        </span>
        <Switch label={view.switch_label} checked={view.on} disabled={exp.busy.has("switch")} onChange={exp.toggle} />
      </div>
    </div>
  );
}
