import { useCallback, useState } from "react";
import { useApi } from "../../api";
import type { ConnectorLine } from "../../bindings/ConnectorLine";
import type { LineActionKind } from "../../bindings/LineActionKind";
import type { StoreAction } from "../../bindings/StoreAction";
import type { StoreRow } from "../../bindings/StoreRow";
import type { StoresSection } from "../../bindings/StoresSection";
import type { SyncProgress } from "../../bindings/SyncProgress";
import { brandIdOf } from "../../brand/brands";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { PadGlyph } from "../../pad/glyphs";
import { usePad } from "../../pad/padContext";
import { usePadAction } from "../../pad/usePadAction";
import { useShell } from "../../shell/context";
import { useDisplay } from "../../shell/display";
import { useSync } from "../../shell/sync";
import { asDisconnectStore, asSyncScope } from "../../api/closedSets";
import { messageOf } from "../../shell/useUndoable";
import { StoreSignInDialog } from "../../tv/StoreSignInDialog";
import { ApiKeyDialog } from "./ApiKeyDialog";
import { CodeDialog } from "./CodeDialog";
import { ConnectorLineView } from "./ConnectorLine";
import { SteamKeyField } from "./SteamKeyField";
import { ExperimentalRows } from "./ExperimentalRows";
import { LauncherRows } from "./LauncherRows";
import { LoginWindowFlow } from "./LoginWindowFlow";
import { Section } from "./Section";
import { SteamDialog } from "./SteamDialog";
import { t } from "../../i18n/t";

export type Connecting = { store: StoreRow } | null;

const NOT_CONNECTED = "var(--k-6d6786, #6d6786)";
const VARIANT = { connect: "secondary", change_key: "ghost", disconnect: "ghost", turn_on: "secondary", turn_off: "ghost" } as const;

type RowSync = { running: boolean; own: boolean; progress: SyncProgress | null; cancel: string };

/** While this store syncs from this page the line shows the live count and Cancel, whatever the loaded view said. */
function liveLine(line: ConnectorLine, live: RowSync, id: string): ConnectorLine {
  if (!live.running || !live.progress || (live.progress.store !== id && !live.own)) return line;
  return { ...line, state: "syncing", icon: "arrows-clockwise", tone: "plain", text: live.progress.text, action: live.own ? { kind: "cancel", label: live.cancel } : null, sync_now: false, why: null };
}

/** Sign-in in a browser happens on a computer; a TV only shows where the store stands (frame 1r: no QR code, no short link). */
const needsBrowser = (row: StoreRow) => !row.connected && !row.off && (row.connect_flow === "login_window" || row.connect_flow === "code_paste");

function Row({ row, busy, lit, sync: live, onAct, onLine, onCancel, onCheck }: { row: StoreRow; busy: boolean; lit: boolean; sync: RowSync; onAct: (a: StoreAction) => void; onLine: (k: LineActionKind) => void; onCancel: () => void; onCheck: () => void }) {
  const { tv } = useDisplay();
  const elsewhere = tv && needsBrowser(row);
  const [signIn, setSignIn] = useState(false);
  const sync = row.actions.find((a) => a.kind === "sync");
  const text = live.running && live.progress?.store === row.id ? live.progress.text : row.sub;
  const health = live.running && live.progress ? { label: live.progress.chip, tone: "plain" as const } : row.health;
  const line = row.line ? liveLine(row.line, live, row.id) : null;
  return (
    <div className="st-row st-store" data-connected={row.connected} data-store-id={row.id}>
      <BrandLogo id={brandIdOf(row.id) ? row.id : row.name} size={tv ? 26 : 20} tile={tv ? 48 : 36} color={row.connected ? undefined : NOT_CONNECTED} className="st-brand" />
      <span className="st-row-text">
        <span className="st-row-head">
          <span className="st-row-label">{row.name}</span>
          {row.experimental && <span className="m-unofficial">{t("Experimental")}</span>}
          {!line && health && (
            <span className="st-health" data-tone={health.tone}>
              {health.label}
            </span>
          )}
        </span>
        {row.account && <span className="st-row-sub st-row-account">{row.account}</span>}
        {line ? <ConnectorLineView line={line} lit={lit} disabled={busy} onAction={onLine} onSyncNow={sync ? () => onAct(sync) : undefined} /> : <span className="st-row-sub">{text}</span>}
        {row.key_field && <SteamKeyField field={row.key_field} onSaved={onCheck} />}
        {elsewhere && <span className="st-row-sub st-row-elsewhere">{t("Connect stores on your computer")}</span>}
      </span>
      {sync && live.own && !line ? (
        <Button size="sm" variant="ghost" onClick={onCancel}>
          {live.cancel}
        </Button>
      ) : (
        sync && !live.own && !line?.sync_now && !line?.action && <Button variant="ghost" iconOnly icon="arrows-clockwise" aria-label={sync.label} title={sync.label} disabled={busy} aria-busy={busy} onClick={() => onAct(sync)} />
      )}
      {elsewhere && (
        <Button variant="ghost" aria-haspopup="dialog" onClick={() => setSignIn(true)}>
          {t("Finish on your computer")}
        </Button>
      )}
      {signIn && <StoreSignInDialog store={row.name} brandId={brandIdOf(row.id) ? row.id : row.name} onDone={onCheck} onClose={() => setSignIn(false)} />}
      {row.actions.map(
        (a) =>
          a.kind !== "sync" && !(elsewhere && a.kind === "connect") && (
            <Button key={a.kind} variant={VARIANT[a.kind]} disabled={live.running} onClick={() => onAct(a)}>
              {a.label}
            </Button>
          ),
      )}
    </div>
  );
}

type StatusProps = { status: StoresSection["status"]; onSyncAll: () => void; onCancel: () => void; running: string | null; progress: SyncProgress | null };

function Status({ status, onSyncAll, onCancel, running, progress }: StatusProps) {
  return (
    <div className="st-sync" data-ok={status.ok}>
      <Icon name={status.ok ? "check-circle" : "warning-circle"} size={22} />
      <span className="st-row-text">
        <span className="st-row-label">{status.title}</span>
        <span className="st-row-sub">{running === "all" && progress ? progress.text : status.sub}</span>
      </span>
      {status.sync_all && !running && (
        <Button size="sm" variant="ghost" onClick={onSyncAll}>
          {status.sync_all}
        </Button>
      )}
      {running === "all" && (
        <Button size="sm" variant="ghost" onClick={onCancel}>
          {status.cancel}
        </Button>
      )}
    </div>
  );
}

const deckHint = () => [["a", t("Reconnect")], ["y", t("Refresh")], ["b", t("Back")]] as const;

/** On a TV or the Deck the connector rows say what the face buttons do (v22 frame 08). */
export function DeckHint() {
  const { glyphs } = usePad();
  return (
    <ul className="st-deck-hint" aria-label={t("Controller buttons")} data-testid="deck-hint">
      {deckHint().map(([button, label]) => (
        <li key={button}>
          <PadGlyph button={button} set={glyphs} />
          <span>{label}</span>
        </li>
      ))}
    </ul>
  );
}

export function Stores({ section, onChanged }: { section: StoresSection; onChanged: () => void }) {
  const api = useApi();
  const toast = useToast();
  const shell = useShell();
  const [connecting, setConnecting] = useState<Connecting>(null);
  const sync = useSync();
  const fail = (e: unknown) => toast(messageOf(e));

  const act = (row: StoreRow, action: StoreAction) => {
    if (action.kind === "connect" || action.kind === "change_key") return setConnecting({ store: row });
    if (action.kind === "turn_on" || action.kind === "turn_off") {
      return void api.setConnectorOff(row.id, action.kind === "turn_off").then((change) => {
        if (change.toast) toast(change.toast);
        shell.bumpRevision();
        onChanged();
      }, fail);
    }
    if (action.kind === "disconnect") {
      const store = asDisconnectStore(row.id);
      if (!store) return;
      return void api.disconnectStore(store).then((done) => {
        toast(done.toast);
        shell.bumpRevision();
        onChanged();
      }, fail);
    }
    const scope = asSyncScope(row.id);
    if (scope) sync.start(scope);
  };
  const { tv } = useDisplay();
  usePadAction("pad-y", () => {
    const id = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("[data-store-id]")?.dataset.storeId;
    const scope = id ? asSyncScope(id) : null;
    if (!scope || sync.scope !== null) return false;
    sync.start(scope);
    return true;
  });
  const [paste, setPaste] = useState(false);
  const close = useCallback(() => {
    setConnecting(null);
    setPaste(false);
  }, []);
  const fallback = useCallback(() => setPaste(true), []);
  const flow = connecting?.store.connect_flow;
  const savedScope = connecting ? asSyncScope(connecting.store.id) : null;
  const onKeySaved = () => {
    onChanged();
    if (savedScope) sync.start(savedScope);
  };
  const [showByHand, setShowByHand] = useState(false);
  const line = section.by_hand_line;
  const main = line ? section.rows.filter((r) => !r.by_hand) : section.rows;
  const byHand = line ? section.rows.filter((r) => r.by_hand) : [];
  const litId = section.rows.find((r) => r.line?.action?.kind === "reconnect")?.id ?? null;
  const lineAction = (r: StoreRow, kind: LineActionKind) => {
    if (kind === "connect" || kind === "reconnect") return setConnecting({ store: r });
    if (kind === "cancel") return connecting?.store.id === r.id && sync.scope === null ? close() : sync.cancel();
    const scope = asSyncScope(r.id);
    if (scope) sync.start(scope);
  };
  const renderRow = (r: StoreRow) => {
    const mine = sync.scope === "all" ? r.connected : sync.scope === r.id;
    return <Row key={r.id} row={r} lit={r.id === litId} busy={sync.scope !== null} sync={{ running: mine, own: sync.scope === r.id, progress: sync.progress, cancel: section.status.cancel }} onAct={(a) => act(r, a)} onLine={(k) => lineAction(r, k)} onCancel={sync.cancel} onCheck={onChanged} />;
  };

  return (
    <Section head={section.head}>
      <Status status={section.status} onSyncAll={() => sync.start("all")} onCancel={sync.cancel} running={sync.scope} progress={sync.progress} />
      {tv && <DeckHint />}
      {main.map(renderRow)}
      {line && (
        <div className="st-row st-store st-byhand">
          <span className="st-tile st-tile-letter" data-on="false">
            <Icon name="hand" size={18} />
          </span>
          <span className="st-row-text">
            <span className="st-row-label">{line.title}</span>
            <span className="st-row-sub">
              {line.names}. {line.sub}
            </span>
          </span>
          <Button size="sm" variant="ghost" aria-expanded={showByHand} aria-controls="st-byhand-list" onClick={() => setShowByHand((v) => !v)}>
            {showByHand ? line.hide : line.show}
          </Button>
        </div>
      )}
      {(showByHand || !line) && byHand.length > 0 && (
        <div id="st-byhand-list" className="st-byhand-list">
          {byHand.map(renderRow)}
        </div>
      )}
      <LauncherRows />
      <ExperimentalRows reconnectTaken={litId !== null} />
      {connecting && flow === "steam_keys" && <SteamDialog onClose={close} onSaved={onKeySaved} />}
      {connecting && flow === "api_key" && <ApiKeyDialog store={connecting.store.id} onClose={close} onSaved={onKeySaved} />}
      {connecting && flow === "login_window" && !paste && connecting.store.login_window && (
        <LoginWindowFlow store={connecting.store.id} copy={connecting.store.login_window} onClose={close} onConnected={onChanged} onFallback={fallback} />
      )}
      {connecting && (flow === "code_paste" || (flow === "login_window" && paste)) && connecting.store.code_dialog && (
        <CodeDialog store={connecting.store.id} copy={connecting.store.code_dialog} onClose={close} onConnected={onChanged} />
      )}
    </Section>
  );
}
