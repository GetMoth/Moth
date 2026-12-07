import type { ReactNode } from "react";
import type { ConnectorLine } from "../../bindings/ConnectorLine";
import type { FirstRunSourceTile } from "../../bindings/FirstRunSourceTile";
import type { LineActionKind } from "../../bindings/LineActionKind";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Switch } from "../../components/Switch";
import { ConnectorLineView } from "../settings/ConnectorLine";
import { isLive } from "./sourceConnect";
import { t } from "../../i18n/t";

export type Waiting = { id: string; text: string; cancel: string };

type BlockProps = {
  tile: FirstRunSourceTile;
  online: boolean;
  controller: boolean;
  busy: boolean;
  waiting: Waiting | null;
  blocked: boolean;
  pairLabel: string;
  first?: boolean;
  /** The connect button's label when not "Connect": "Sign in" on a store this computer already found games for. */
  connectLabel?: string;
  onConnect: () => void;
  onDisconnect: () => void;
  onPair: () => void;
  onLine: (kind: LineActionKind) => void;
  onWaitingCancel: () => void;
  onTurnOff: (off: boolean) => void;
};

/** The state block of one source (tile or row): one component for every state of v22 frames 1a to 1h and 2a to 2k. */
export function SourceStateBlock(p: BlockProps) {
  const { tile } = p;
  const live = isLive(tile);
  const ours = p.waiting?.id === tile.id;
  let body: ReactNode;
  if (p.blocked) {
    body = (
      <>
        <p className="fr-src-note">{tile.cannot_open}</p>
        <Button variant="secondary" size="sm" icon="devices" onClick={p.onPair}>
          {p.pairLabel}
        </Button>
      </>
    );
  } else if (ours && p.waiting) {
    const line: ConnectorLine = { state: "connecting", icon: "hourglass", tone: "plain", text: p.waiting.text, action: { kind: "cancel", label: p.waiting.cancel }, sync_now: false, why: null, inbox: null };
    body = <ConnectorLineView line={line} onAction={p.onWaitingCancel} />;
  } else if (live) {
    body = (
      <>
        <span className="fr-src-status">
          <Icon name="check-circle" fill size={16} />
          <span>{tile.status}</span>
        </span>
        {tile.account && <span className="fr-src-account">{tile.account}</span>}
        {tile.can_turn_off && <Switch label={tile.switch_label} checked={!tile.off} disabled={p.busy} onChange={(on) => p.onTurnOff(!on)} />}
        {tile.can_disconnect && !p.controller && (
          <Button variant="ghost" size="sm" disabled={p.busy} onClick={p.onDisconnect}>
            {tile.disconnect_label}
          </Button>
        )}
      </>
    );
  } else if (tile.state === "not_connected") {
    body = p.online ? (
      <Button data-first-connect={p.first ? "" : undefined} variant="secondary" size="sm" disabled={p.busy} onClick={p.onConnect}>
        {p.connectLabel ?? t("Connect")}
      </Button>
    ) : (
      <span className="fr-src-offline">
        <Icon name="wifi-slash" size={16} />
        {tile.offline_status}
      </span>
    );
  } else {
    body = (
      <>
        <ConnectorLineView line={tile.line} disabled={p.busy} onAction={p.onLine} />
        {tile.can_turn_off && !tile.off_by_moth && <Switch label={tile.switch_label} checked={!tile.off} disabled={p.busy} onChange={(on) => p.onTurnOff(!on)} />}
      </>
    );
  }
  return (
    <div className="fr-src-state" data-state={tile.state} data-offline={!p.online && !live ? "true" : undefined}>
      {body}
    </div>
  );
}
