import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useApi } from "../../api";
import { brandColor } from "../../brand/brands";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunSourceTile } from "../../bindings/FirstRunSourceTile";
import type { FirstRunView } from "../../bindings/FirstRunView";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Input } from "../../components/Input";
import { useToast } from "../../components/toast-context";
import { MothSwarm } from "../../fx";
import { useSync } from "../../shell/sync";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";
import { Dots } from "./parts";
import { useScreenActions } from "./screenActions";
import { PairFlow } from "../pairing/PairFlow";
import { SourceStateBlock } from "./sourceFlows";
import { isLive, onLineAction, useController, useOnline, useSourceConnect } from "./sourceConnect";

export type StoresProps = {
  copy: FirstRunCopy;
  view: FirstRunView;
  onBack: () => void;
  onNext: () => void;
  onConnected: (store: string) => void;
  onChanged: () => void;
};

type SteamMode = "idle" | "window" | "name";

function Tile({ tile, children }: { tile: FirstRunSourceTile; children: ReactNode }) {
  const style = { "--brand": brandColor(tile.id) } as CSSProperties;
  return (
    <li className="fr-store" data-store={tile.id} data-state={tile.state} style={style}>
      <span className="fr-tile-logo">
        <BrandLogo id={tile.id} size={22} color="currentColor" />
      </span>
      <span className="fr-store-head">
        <span className="fr-tile-name">{tile.name}</span>
        {tile.experimental && <span className="m-unofficial">{t("Experimental")}</span>}
      </span>
      <span className="fr-store-reads">{tile.reads}</span>
      {tile.unofficial && !isLive(tile) && <span className="fr-store-unofficial">{tile.unofficial}</span>}
      {children}
    </li>
  );
}

/**
 * v22 request 01, screen 1. Three equal tiles. Steam signs in through its own window (OpenID, checked by Rust); the profile-name
 * field is the fallback. Continue is always lit and never waits for an import; Skip for now goes on the same way.
 */
export function Stores({ copy, view, onBack, onNext, onConnected, onChanged }: StoresProps) {
  const api = useApi();
  const toast = useToast();
  const sync = useSync();
  const online = useOnline();
  const controller = useController();
  const s = view.stores;
  const f = s.steam_fallback;
  const [mode, setMode] = useState<SteamMode>("idle");
  const [typed, setTyped] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [pairing, setPairing] = useState(false);
  const [asking, setAsking] = useState(false);
  const flows = useSourceConnect({ onConnected, onChanged });
  const { markBlocked } = flows;
  const steam = s.tiles.find((tile) => tile.id === "steam");
  const continueRef = useRef<HTMLButtonElement | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);

  const finished = useCallback(
    (ok: boolean, message: string) => {
      setMode("idle");
      setError(null);
      toast(message);
      if (ok) {
        onConnected("steam");
        onChanged();
      }
    },
    [onChanged, onConnected, toast],
  );

  const latest = useRef({ finished, markBlocked });
  useEffect(() => {
    latest.current = { finished, markBlocked };
  });

  useEffect(() => {
    if (mode !== "window") return undefined;
    let open = true;
    const off = api.onStoreConnected((r) => {
      if (r.store !== "steam" || !open) return;
      open = false;
      latest.current.finished(r.ok, r.message);
    });
    api.steamLoginStart().catch(() => {
      if (!open) return;
      open = false;
      setMode("idle");
      latest.current.markBlocked("steam");
    });
    return () => {
      open = false;
      off();
      void api.steamLoginCancel().catch(() => undefined);
    };
  }, [api, mode]);

  const connectByName = () => {
    if (!typed.trim() || asking) return;
    setAsking(true);
    setError(null);
    api
      .steamConnectProfile(typed.trim())
      .then(
        (r) => finished(r.ok, r.message),
        (e: unknown) => setError(messageOf(e)),
      )
      .finally(() => setAsking(false));
  };

  const { scope, start } = sync;
  const retrySteam = useCallback(() => {
    if (scope === null) start("steam");
  }, [scope, start]);
  const privateGames = !!steam?.private_games;
  useEffect(() => {
    if (!privateGames) return undefined;
    window.addEventListener("focus", retrySteam);
    return () => window.removeEventListener("focus", retrySteam);
  }, [privateGames, retrySteam]);

  const allLive = s.tiles.length > 0 && s.tiles.every(isLive);
  useEffect(() => {
    if (allLive) continueRef.current?.focus({ preventScroll: true });
  }, [allLive]);
  const connectedAtStart = useRef(s.connected);
  useEffect(() => {
    (connectedAtStart.current === 0 ? rootRef.current?.querySelector<HTMLElement>("[data-first-connect]") : continueRef.current)?.focus({ preventScroll: true });
  }, []);
  useScreenActions({ primary: onNext, skip: onNext });

  const connect = (tile: FirstRunSourceTile) => (tile.id === "steam" ? setMode("window") : flows.connect(tile));
  const first = s.tiles.find((tile) => tile.state === "not_connected")?.id;

  return (
    <div ref={rootRef} className="fr-col fr-col-stores">
      <Dots copy={copy} step="stores" />
      <div className="fr-text fr-rise">
        <h2 className="fr-h2">{s.title}</h2>
        <p className="fr-body">{s.sub}</p>
      </div>
      {!online && (
        <p className="fr-note fr-offline-note" role="status">
          <Icon name="wifi-slash" />
          {s.offline_note}
        </p>
      )}
      <ul className="fr-stores" aria-label={s.title}>
        {s.tiles.map((tile) => {
          const waiting =
            tile.id === "steam" && mode === "window"
              ? { id: "steam", text: f.waiting, cancel: f.cancel }
              : flows.waiting?.id === tile.id
                ? { id: tile.id, text: flows.waiting.login_window?.waiting ?? "", cancel: f.cancel }
                : tile.state === "connecting"
                  ? { id: tile.id, text: tile.status, cancel: f.cancel }
                  : null;
          return (
            <Tile key={tile.id} tile={tile}>
              {!(tile.id === "steam" && mode === "name") && (
                <SourceStateBlock
                  tile={tile}
                  online={online}
                  controller={controller}
                  busy={flows.busy === tile.id}
                  waiting={waiting}
                  blocked={flows.blocked.has(tile.id)}
                  pairLabel={s.pair_button}
                  first={tile.id === first}
                  onConnect={() => connect(tile)}
                  onDisconnect={() => flows.disconnect(tile)}
                  onPair={() => setPairing(true)}
                  onLine={(kind) => onLineAction(tile, kind, flows)}
                  onWaitingCancel={() => (tile.id === "steam" ? setMode("idle") : flows.cancelWaiting())}
                  onTurnOff={(off) => flows.turnOff(tile, off)}
                />
              )}
              {tile.id === "steam" && mode === "window" && (
                <button type="button" className="st-link" onClick={() => setMode("name")}>
                  {f.use_name}
                </button>
              )}
              {tile.id === "steam" && mode === "name" && (
                <form
                  className="fr-steam-name"
                  onSubmit={(e) => {
                    e.preventDefault();
                    connectByName();
                  }}
                >
                  <Input label={f.label} placeholder={f.placeholder} value={typed} autoComplete="off" spellCheck={false} onChange={(e) => setTyped(e.target.value)} />
                  <button type="button" className="st-link" onClick={() => void api.openLink(f.find_url).catch((e: unknown) => toast(messageOf(e)))}>
                    {f.find_link}
                  </button>
                  {error && (
                    <span role="alert" className="au-error">
                      <Icon name="warning-circle" />
                      {error}
                    </span>
                  )}
                  <span className="fr-steam-name-actions">
                    <Button variant="secondary" size="sm" type="submit" disabled={asking || !typed.trim()}>
                      {f.connect}
                    </Button>
                    <button type="button" className="st-link" onClick={() => setMode("window")}>
                      {f.use_window}
                    </button>
                  </span>
                </form>
              )}
            </Tile>
          );
        })}
      </ul>
      {steam?.private_games && (
        <div className="fr-private" role="status" data-testid="steam-private">
          <Icon name="eye-slash" size={22} />
          <span className="fr-private-text">
            <strong>{s.steam_private.heading}</strong>
            <span>{s.steam_private.body}</span>
          </span>
          <Button variant="secondary" size="sm" onClick={() => void api.openLink(s.steam_private.settings_url).catch((e: unknown) => toast(messageOf(e)))}>
            {s.steam_private.open_settings}
          </Button>
          <Button variant="ghost" size="sm" disabled={sync.scope !== null} onClick={retrySteam}>
            {s.steam_private.try_again}
          </Button>
        </div>
      )}
      {flows.dialogs}
      <div className="fr-actions fr-actions-stores">
        <Button variant="ghost" className="fr-quiet fr-back" onClick={onBack}>
          {s.back_label}
        </Button>
        <p className="fr-local">
          <Icon name="lock-simple" />
          {s.local_line}
        </p>
        <span className="fr-actions-right">
          <Button variant="ghost" className="fr-quiet" onClick={onNext}>
            {s.skip_label}
          </Button>
          <span className="fr-cta">
            <span className="fr-cta-moths" aria-hidden="true">
              <MothSwarm n={8} size={1} pad={26} behind />
            </span>
            <Button ref={continueRef} variant="primary" className="fr-primary fr-primary-sm" onClick={onNext}>
              {s.continue_label}
              <Icon name="arrow-right" />
            </Button>
          </span>
        </span>
      </div>
      {pairing && <PairFlow onClose={() => setPairing(false)} />}
    </div>
  );
}
