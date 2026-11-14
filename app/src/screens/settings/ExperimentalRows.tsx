import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { useApi } from "../../api";
import type { ConnectCopy } from "../../bindings/ConnectCopy";
import type { ConnectorButton } from "../../bindings/ConnectorButton";
import type { ConnectorRow } from "../../bindings/ConnectorRow";
import type { ExperimentalChange } from "../../bindings/ExperimentalChange";
import type { ExperimentalView } from "../../bindings/ExperimentalView";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { Switch } from "../../components/Switch";
import { useToast } from "../../components/toast-context";
import { useShell } from "../../shell/context";
import type { LineActionKind } from "../../bindings/LineActionKind";
import { ConnectorLineView } from "./ConnectorLine";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";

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
    const run = id === "nintendo" ? api.startNintendoLogin() : api.openPsnTokenPage();
    run.catch((e: unknown) => setError(messageOf(e)));
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!agreed || !pasted.trim()) return;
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
    <Dialog title={copy.title} closeLabel="Close" onClose={onClose} className="st-steam st-exp-dialog" dismissOnBackdrop={false}>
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
        <div>
          <Button size="sm" variant="secondary" icon="arrow-square-out" onClick={open}>
            {copy.open_label}
          </Button>
        </div>
        <Input label={copy.field_label} placeholder={copy.field_placeholder} value={pasted} autoComplete="off" spellCheck={false} onChange={(e) => setPasted(e.target.value)} />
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
          <Button variant="primary" type="submit" disabled={busy || !agreed || !pasted.trim()}>
            {copy.connect_label}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** Settings → Stores: "Experimental connectors" (Phase 15b). Off by default; nothing unofficial shows while it's off. */
export function ExperimentalRows({ reconnectTaken = false }: { reconnectTaken?: boolean }) {
  const api = useApi();
  const toast = useToast();
  const shell = useShell();
  const [view, setView] = useState<ExperimentalView | null>(null);
  const [connecting, setConnecting] = useState<string | null>(null);
  const inflight = useRef(new Set<string>());
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());

  useEffect(() => {
    api.getExperimental().then(setView, (e: unknown) => toast(messageOf(e)));
  }, [api, toast]);

  const done = useCallback(
    (change: ExperimentalChange) => {
      setView(change.view);
      if (change.toast) toast(change.toast);
      shell.bumpRevision();
    },
    [shell, toast],
  );

  const apply = (key: string, run: () => Promise<ExperimentalChange>) => {
    if (inflight.current.has(key)) return;
    inflight.current.add(key);
    setBusy(new Set(inflight.current));
    run()
      .then(done, (e: unknown) => toast(messageOf(e)))
      .finally(() => {
        inflight.current.delete(key);
        setBusy(new Set(inflight.current));
      });
  };

  const act = (row: ConnectorRow, b: ConnectorButton) => {
    if (b.kind === "connect") return setConnecting(row.id);
    if (b.kind === "turn_on" || b.kind === "turn_off") return apply(row.id, () => api.setConnectorOff(row.id, b.kind === "turn_off"));
    apply(row.id, () => (b.kind === "sync" ? api.syncExperimental(row.id) : api.disconnectExperimental(row.id)));
  };

  const onLine = (row: ConnectorRow, kind: LineActionKind) => {
    if (kind === "connect" || kind === "reconnect") return setConnecting(row.id);
    if (kind !== "cancel") apply(row.id, () => api.syncExperimental(row.id));
  };
  const litId = reconnectTaken ? null : (view?.rows.find((r) => r.line.action?.kind === "reconnect")?.id ?? null);

  if (!view) return null;
  return (
    <div className="st-launchers st-experimental" aria-label={view.title} role="group">
      <div className="st-row">
        <span className="st-row-text">
          <span className="st-row-label">{view.switch_label}</span>
          <span className="st-row-sub">{view.switch_sub}</span>
        </span>
        <Switch label={view.switch_label} checked={view.on} disabled={busy.has("switch")} onChange={(on) => apply("switch", () => api.setExperimental(on))} />
      </div>
      {view.rows.map((r) => (
        <div key={r.id} className="st-row st-store" data-connected={r.connected} data-testid={`experimental-${r.id}`}>
          <span className="st-tile st-tile-letter" data-on={r.connected}>
            {r.name.charAt(0)}
          </span>
          <span className="st-row-text">
            <span className="st-row-head">
              <span className="st-row-label">{r.name}</span>
              <span className="m-unofficial">{r.tag}</span>
            </span>
            <ConnectorLineView line={r.line} lit={r.id === litId} disabled={busy.has(r.id)} onAction={(k) => onLine(r, k)} onSyncNow={() => apply(r.id, () => api.syncExperimental(r.id))} />
          </span>
          {r.actions.filter((b) => b.kind !== "sync").map((b) => (
            <Button key={b.kind} variant={b.kind === "connect" || b.kind === "turn_on" ? "secondary" : "ghost"} className={b.kind === "disconnect" ? "btn-danger" : undefined} disabled={busy.has(r.id)} onClick={() => act(r, b)}>
              {b.label}
            </Button>
          ))}
        </div>
      ))}
      {connecting && <ExperimentalConnectDialog id={connecting} onClose={() => setConnecting(null)} onConnected={done} />}
    </div>
  );
}
