import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useApi } from "../../api";
import { brandColor } from "../../brand/brands";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunSourceTile } from "../../bindings/FirstRunSourceTile";
import type { FirstRunView } from "../../bindings/FirstRunView";
import type { LocalStore } from "../../bindings/LocalStore";
import type { StoreLocalRead } from "../../bindings/StoreLocalRead";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { MothSwarm } from "../../fx";
import { useSync } from "../../shell/sync";
import { usePhonePlatform } from "../../shell/usePhonePlatform";
import { messageOf } from "../../shell/useUndoable";
import { num, t, tp } from "../../i18n/t";
import { Dots } from "./parts";
import { PhoneScreen } from "./phoneParts";
import { PricesKey } from "../settings/PricesKey";
import { SteamDialog } from "../settings/SteamDialog";
import { SteamQr } from "../settings/SteamQr";
import { useScreenActions } from "./screenActions";
import { PairFlow } from "../pairing/PairFlow";
import { FileImportRow } from "./FileImportRow";
import { SourceStateBlock } from "./sourceFlows";
import { isLive, onLineAction, useController, useOnline, useSourceConnect } from "./sourceConnect";

export type StoresProps = {
  copy: FirstRunCopy;
  view: FirstRunView;
  /** Suggestions the person said "Not now" to during this first run. */
  hidden: ReadonlySet<string>;
  onHide: (id: string) => void;
  onBack: () => void;
  onNext: () => void;
  onConnected: (store: string) => void;
  onChanged: () => void;
  /** The phone's step 3: compact rows, the pair tile moved to step 1, and once paired the stores that came over by sync. */
  phone?: boolean;
};

type SteamMode = "idle" | "qr" | "window" | "profile" | "key";

function Tile({ tile, local, children }: { tile: FirstRunSourceTile; local?: ReactNode; children: ReactNode }) {
  const style = { "--brand": brandColor(tile.id) } as CSSProperties;
  return (
    <li className="fr-store" data-store={tile.id} data-state={tile.state} data-found={local ? "" : undefined} style={style}>
      <span className="fr-store-top">
        <span className="fr-tile-logo">
          <BrandLogo id={tile.id} size={22} color="currentColor" />
        </span>
        <span className="fr-store-head">
          <span className="fr-tile-name">{tile.name}</span>
          {tile.experimental && <span className="m-unofficial">{t("Experimental")}</span>}
        </span>
      </span>
      {local ?? <span className="fr-store-reads">{tile.reads}</span>}
      {tile.unofficial && !isLive(tile) && <span className="fr-store-unofficial">{tile.unofficial}</span>}
      {children}
    </li>
  );
}

const LOCAL_STORES: readonly LocalStore[] = ["gog", "epic"];

/** A count with its number lit, as the Steam library step writes it. */
function Lit({ n, text }: { n: number; text: string }) {
  const raw = String(n);
  const at = text.indexOf(raw);
  if (at < 0) return <span>{text}</span>;
  return (
    <span className="fr-local-fig">
      {text.slice(0, at)}
      <b>{num(n)}</b>
      {text.slice(at + raw.length)}
    </span>
  );
}

/**
 * What this computer found for GOG or Epic before any sign-in (`first_run_store_read`): the installed count, or the
 * games and hours GOG Galaxy or Heroic hold, then the line asking for the sign-in that brings the whole library.
 * Nothing when nothing was found, the store is signed in, or the tile is live.
 */
function localBlock(tile: FirstRunSourceTile, read: StoreLocalRead | undefined): ReactNode {
  if (!read || read.signed_in || read.source === "none" || isLive(tile)) return null;
  if (read.source === "installed") {
    return (
      <span className="fr-store-local">
        <Lit n={read.installed} text={tp(read.installed, "{} installed game", "{} installed games")} />
        <span className="fr-store-reads">{read.store === "epic" ? t("Sign in to Epic to see your whole library") : t("Sign in to GOG to see your whole library")}</span>
      </span>
    );
  }
  const hours = read.minutes === null ? null : Math.round(Number(read.minutes) / 60);
  return (
    <span className="fr-store-local">
      <span className="fr-local-source">
        <Icon name="desktop" size={14} />
        {read.source === "galaxy" ? t("From GOG Galaxy on this computer") : t("From Heroic on this computer")}
      </span>
      <span className="fr-local-figs">
        <Lit n={read.games} text={tp(read.games, "{} game", "{} games")} />
        {hours !== null && <Lit n={hours} text={tp(hours, "{} hour", "{} hours")} />}
      </span>
      <span className="fr-store-reads">{t("Sign in for your whole library and hours")}</span>
    </span>
  );
}

/** The pairing card, a tile among the consoles: show a code here or enter one from the other device. */
function PairTile({ pair, onPair }: { pair: FirstRunView["sources"]["pair"]; onPair: () => void }) {
  return (
    <li className="fr-store fr-pair-tile" data-store="pair">
      <span className="fr-store-top">
        <span className="fr-tile-logo">
          <Icon name="devices" size={22} />
        </span>
        <span className="fr-store-head">
          <span className="fr-tile-name">{pair.title}</span>
        </span>
      </span>
      <span className="fr-store-reads">{pair.body}</span>
      <span className="fr-pair-actions">
        <Button variant="secondary" size="sm" icon="qr-code" onClick={onPair}>
          {pair.show_code}
        </Button>
        <Button variant="secondary" size="sm" icon="keyboard" onClick={onPair}>
          {pair.enter_code}
        </Button>
      </span>
    </li>
  );
}

/** The optional price key, so deals work from the first evening. */
function PricesRow({ copy }: { copy: FirstRunView["stores"]["prices"] }) {
  const api = useApi();
  const [saved, setSaved] = useState(false);
  const [open, setOpen] = useState(false);
  const refresh = useCallback(() => {
    api.getPricesSetup().then(
      (p) => setSaved(p.key_saved),
      () => setSaved(false),
    );
  }, [api]);
  useEffect(refresh, [refresh]);
  return (
    <div className="fr-prices" data-saved={saved}>
      <span className="fr-tile-logo">
        <Icon name="tag" size={20} />
      </span>
      <span className="fr-source-text">
        <span className="fr-tile-name">{copy.title}</span>
        <span className="fr-store-reads">{saved ? copy.saved : copy.body}</span>
      </span>
      <Button variant="secondary" size="sm" onClick={() => setOpen(true)}>
        {saved ? copy.change : copy.add}
      </Button>
      {open && (
        <Dialog title={copy.title} closeLabel={t("Close")} onClose={() => (setOpen(false), refresh())}>
          <PricesKey />
        </Dialog>
      )}
    </div>
  );
}

/** How many games came in so far, and from where. */
function Meter({ total, text, label, tiles, found }: { total: number; text: string; label: string; tiles: FirstRunSourceTile[]; found: Partial<Record<string, StoreLocalRead>> }) {
  const parts = tiles
    .map((tile) => {
      const read = found[tile.id];
      const here = read && !read.signed_in && read.source !== "none" && !isLive(tile) ? read.games : 0;
      return { id: tile.id, name: tile.name, games: isLive(tile) ? tile.games : here };
    })
    .filter((part) => part.games > 0);
  if (total === 0) return null;
  return (
    <div className="fr-meter" aria-live="polite" data-testid="games-found">
      <span className="fr-meter-count">
        {text}
        <small>{label}</small>
      </span>
      <span className="fr-meter-bar" aria-hidden="true">
        {parts.map((tile) => (
          <i key={tile.id} style={{ flexGrow: tile.games, background: brandColor(tile.id) }} />
        ))}
      </span>
      <span className="fr-meter-legend">
        {parts.map((tile) => (
          <span key={tile.id}>
            <b style={{ background: brandColor(tile.id) }} />
            {tile.name} {tile.games.toLocaleString()}
          </span>
        ))}
      </span>
    </div>
  );
}

/**
 * "Where do you play?": every store, console, the pairing card and the optional price key on one screen. Steam connects with the Web API key: Connect opens the key dialog, and the
 * tile carries Rust's warning that Moth does not sign in to Steam. Only when Rust offers them does Connect start elsewhere:
 * the QR code to scan in the Steam app (`steam_fallback.qr`, never on a phone, which cannot scan its own screen) or the
 * Steam window (`steam_fallback.window`), each with "Use a key instead". Continue is always lit and never waits for an
 * import; Skip for now goes on the same way.
 */
export function Stores({ copy, view, hidden, onHide, onBack, onNext, onConnected, onChanged, phone: phoneRun }: StoresProps) {
  const api = useApi();
  const toast = useToast();
  const sync = useSync();
  const online = useOnline();
  const controller = useController();
  const phone = usePhonePlatform(false);
  const s = view.stores;
  const o = view.sources;
  const f = s.steam_fallback;
  const [folderBusy, setFolderBusy] = useState(false);
  const steamFirst: SteamMode = f.qr && !phone ? "qr" : f.window ? "window" : f.profile ? "profile" : "key";
  const [mode, setMode] = useState<SteamMode>("idle");
  const [pairing, setPairing] = useState(false);
  const flows = useSourceConnect({ onConnected, onChanged });
  const [localReads, setLocalReads] = useState<Partial<Record<string, StoreLocalRead>>>({});
  const found = useRef(onConnected);
  useEffect(() => {
    found.current = onConnected;
  }, [onConnected]);
  useEffect(() => {
    let live = true;
    const look = () => {
      for (const store of LOCAL_STORES) {
        api.getStoreLocalRead(store).then(
          (read) => {
            if (!live) return;
            setLocalReads((all) => ({ ...all, [store]: read }));
            if (!read.signed_in && (read.source === "galaxy" || read.source === "heroic") && read.games > 0) found.current(`here:${store}`);
          },
          () => undefined,
        );
      }
    };
    look();
    window.addEventListener("focus", look);
    return () => {
      live = false;
      window.removeEventListener("focus", look);
    };
  }, [api]);
  const { markBlocked } = flows;
  const steam = s.tiles.find((tile) => tile.id === "steam");
  const continueRef = useRef<HTMLButtonElement | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);

  const finished = useCallback(
    (ok: boolean, message: string | null) => {
      setMode("idle");
      if (message) toast(message);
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

  const allTiles = [...s.tiles, ...o.tiles];
  const storeTiles = [...s.tiles, ...o.tiles.filter((tile) => tile.id === "itch")];
  const deviceTiles = o.tiles.filter((tile) => tile.id !== "itch");
  const allLive = allTiles.length > 0 && allTiles.every(isLive);
  useEffect(() => {
    if (allLive) continueRef.current?.focus({ preventScroll: true });
  }, [allLive]);
  const connectedAtStart = useRef(s.connected);
  useEffect(() => {
    (connectedAtStart.current === 0 ? rootRef.current?.querySelector<HTMLElement>("[data-first-connect]") : continueRef.current)?.focus({ preventScroll: true });
  }, []);
  useScreenActions({ primary: onNext, skip: onNext, swap: () => setPairing(true) });

  const useFolder = useCallback(() => {
    setFolderBusy(true);
    api
      .syncUseDetectedFolder()
      .then(onChanged, (e: unknown) => toast(messageOf(e)))
      .finally(() => setFolderBusy(false));
  }, [api, onChanged, toast]);
  const folder = o.folder && (o.folder.chosen || !hidden.has("folder")) ? o.folder : null;
  const nearby = o.nearby.filter((n) => !hidden.has(`nearby:${n.name}`));

  const connect = (tile: FirstRunSourceTile) => (tile.id === "steam" ? setMode(steamFirst) : flows.connect(tile));
  const first = allTiles.find((tile) => tile.state === "not_connected")?.id;
  const waitingOf = (tile: FirstRunSourceTile) =>
    tile.id === "steam" && mode === "window"
      ? { id: "steam", text: f.waiting, cancel: f.cancel }
      : flows.waiting?.id === tile.id
        ? { id: tile.id, text: flows.waiting.login_window?.waiting ?? "", cancel: f.cancel }
        : tile.state === "connecting"
          ? { id: tile.id, text: tile.status, cancel: f.cancel }
          : null;
  /** Only a Connect button: nothing waits, fails or runs for this tile. */
  const plain = (tile: FirstRunSourceTile) => tile.state === "not_connected" && !waitingOf(tile) && !flows.blocked.has(tile.id) && !(tile.id === "steam" && mode !== "idle");
  const steamWarning = (tile: FirstRunSourceTile) => tile.id === "steam" && f.warning && !isLive(tile) && <span className="fr-store-unofficial">{f.warning}</span>;
  const blockFor = (tile: FirstRunSourceTile, warning = true, connectLabel?: string) => (
    <>
      {warning && steamWarning(tile)}
      {!(tile.id === "steam" && mode === "qr") && (
        <SourceStateBlock
          tile={tile}
          online={online}
          controller={controller}
          busy={flows.busy === tile.id}
          waiting={waitingOf(tile)}
          blocked={flows.blocked.has(tile.id)}
          pairLabel={s.pair_button}
          first={tile.id === first}
          connectLabel={connectLabel}
          onConnect={() => connect(tile)}
          onDisconnect={() => flows.disconnect(tile)}
          onPair={() => setPairing(true)}
          onLine={(kind) => (tile.id === "steam" && kind !== "cancel" ? setMode(steamFirst) : onLineAction(tile, kind, flows))}
          onWaitingCancel={() => (tile.id === "steam" ? setMode("idle") : flows.cancelWaiting())}
          onTurnOff={(off) => flows.turnOff(tile, off)}
        />
      )}
      {tile.id === "steam" && mode === "qr" && (
        <SteamQr
          onDone={(message) => finished(true, message)}
          onCancel={() => setMode("idle")}
          onError={(message) => {
            setMode("idle");
            toast(message);
          }}
          others={{ window: f.window ? () => setMode("window") : undefined, key: () => setMode("key") }}
        />
      )}
      {tile.id === "steam" && mode === "window" && (
        <button type="button" className="st-link" onClick={() => setMode("key")}>
          {f.use_key}
        </button>
      )}
    </>
  );
  const tileFor = (tile: FirstRunSourceTile) => (
    <Tile key={tile.id} tile={tile} local={localBlock(tile, localReads[tile.id])}>
      {blockFor(tile, true, localBlock(tile, localReads[tile.id]) ? t("Sign in") : undefined)}
    </Tile>
  );

  const suggestions = (
    <>
      {!online && (
        <p className="fr-note fr-offline-note" role="status">
          <Icon name="wifi-slash" />
          {s.offline_note}
        </p>
      )}
      {folder && (
        <section className="fr-suggest" aria-label={folder.title} data-testid="folder-suggestion">
          <Icon name="folder-simple" size={22} />
          <span className="fr-suggest-text">
            <strong>{folder.chosen ? folder.done : folder.title}</strong>
            {!folder.chosen && <span>{folder.sub}</span>}
          </span>
          {!folder.chosen && (
            <span className="fr-suggest-actions">
              <Button variant="secondary" size="sm" disabled={folderBusy} onClick={useFolder}>
                {folder.accept}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => onHide("folder")}>
                {folder.decline}
              </Button>
            </span>
          )}
        </section>
      )}
      {nearby.map((n) => (
        <section key={n.name} className="fr-suggest" aria-label={n.title} data-testid="nearby-suggestion">
          <Icon name="wifi-high" size={22} />
          <span className="fr-suggest-text">
            <strong>{n.title}</strong>
          </span>
          <span className="fr-suggest-actions">
            <Button variant="secondary" size="sm" onClick={() => setPairing(true)}>
              {n.accept}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => onHide(`nearby:${n.name}`)}>
              {n.decline}
            </Button>
          </span>
        </section>
      ))}
    </>
  );
  const privateBlock = steam?.private_games && (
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
  );
  const steamDialog = (mode === "key" || mode === "profile") && <SteamDialog profileFirst={mode === "profile"} note={f.warning} onClose={() => setMode("idle")} onSaved={() => finished(true, null)} />;

  if (phoneRun) {
    const c = copy.phone;
    const paired = view.paired;
    const consoles = new Set(deviceTiles.map((tile) => tile.id));
    /** One compact row: a Connect button on the right while that is all it needs, else the whole state block under the name. */
    const row = (tile: FirstRunSourceTile, opts: { line?: string; synced?: boolean; offer: boolean; sub?: ReactNode }) => {
      const compact = plain(tile);
      return (
        <li key={tile.id} className="pf-store" data-store={tile.id} data-state={opts.synced ? "synced" : tile.state} style={{ "--brand": brandColor(tile.id) } as CSSProperties}>
          <span className="fr-tile-logo">
            <BrandLogo id={tile.id} size={20} color="currentColor" />
          </span>
          <span className="pf-store-text">
            <span className="pf-store-name">
              {tile.name}
              {tile.experimental && <span className="m-unofficial">{t("Experimental")}</span>}
            </span>
            <span className="pf-store-reads">{opts.line ?? tile.reads}</span>
          </span>
          {opts.synced ? (
            <span className="pf-synced" aria-hidden="true">
              <Icon name="check-circle" fill />
            </span>
          ) : compact && opts.offer ? (
            <span className="pf-store-action">{blockFor(tile, false)}</span>
          ) : (
            <span />
          )}
          {compact && opts.offer && steamWarning(tile)}
          {!compact && <div className="pf-store-state">{blockFor(tile)}</div>}
          {compact && opts.sub}
        </li>
      );
    };
    const prices = (
      <div className="pf-prices-row">
        <PricesRow copy={s.prices} />
        <FileImportRow onChanged={onChanged} />
      </div>
    );
    const experimentalOffered = allTiles.some((tile) => tile.experimental && !isLive(tile) && !tile.synced_from && (!paired || consoles.has(tile.id)));
    const foot = experimentalOffered && <p className="pf-foot">{c.experimental_note}</p>;
    let groups: ReactNode;
    if (paired) {
      const synced = allTiles.filter((tile) => tile.synced_from || isLive(tile));
      const missing = allTiles.filter((tile) => !synced.includes(tile));
      groups = (
        <>
          {synced.length > 0 && (
            <section className="pf-group" aria-label={paired.synced_label}>
              <p className="fr-group-label">{paired.synced_label}</p>
              <ul className="pf-stores">
                {synced.map((tile) =>
                  isLive(tile)
                    ? row(tile, { line: tile.status, offer: false })
                    : row(tile, {
                        line: tile.synced_line ?? undefined,
                        synced: true,
                        offer: false,
                        sub: consoles.has(tile.id) && (
                          <span className="pf-store-also">
                            {paired.console_also}
                            <Button variant="ghost" size="sm" disabled={!online || flows.busy === tile.id} onClick={() => connect(tile)}>
                              {paired.sign_in_here}
                            </Button>
                          </span>
                        ),
                      }),
                )}
              </ul>
            </section>
          )}
          {privateBlock}
          <section className="pf-group" aria-label={paired.missing_label}>
            <p className="fr-group-label">{paired.missing_label}</p>
            <ul className="pf-stores">{missing.map((tile) => (consoles.has(tile.id) ? row(tile, { offer: true }) : row(tile, { line: paired.connect_there, offer: false })))}</ul>
            {prices}
          </section>
          {foot}
        </>
      );
    } else {
      groups = (
        <>
          <section className="pf-group" aria-label={c.stores_label}>
            <p className="fr-group-label">{c.stores_label}</p>
            <ul className="pf-stores">{storeTiles.map((tile) => row(tile, { offer: true }))}</ul>
          </section>
          {privateBlock}
          <section className="pf-group" aria-label={c.consoles_label}>
            <p className="fr-group-label">{c.consoles_label}</p>
            <ul className="pf-stores">{deviceTiles.map((tile) => row(tile, { offer: true }))}</ul>
          </section>
          {foot}
          <section className="pf-group" aria-label={c.optional_label}>
            <p className="fr-group-label">{c.optional_label}</p>
            {prices}
          </section>
        </>
      );
    }
    return (
      <div ref={rootRef} className="pf-stores-root">
        <PhoneScreen
          dots={<Dots copy={copy} step="stores" phone />}
          title={paired ? paired.stores_title : c.stores_title}
          body={paired ? paired.stores_body : c.stores_body}
          middle={
            <>
              {suggestions}
              {groups}
              {flows.dialogs}
              {steamDialog}
            </>
          }
          primary={{ label: c.continue_label, onClick: onNext }}
          actions={
            <Button variant="ghost" className="fr-quiet" onClick={onNext}>
              {c.skip}
            </Button>
          }
          back={{ label: c.back, onClick: onBack }}
        />
        {pairing && <PairFlow onPaired={onChanged} onClose={() => setPairing(false)} />}
      </div>
    );
  }

  return (
    <div ref={rootRef} className="fr-col fr-col-stores">
      <div className="fr-where-head">
        <div className="fr-text fr-rise">
          <Dots copy={copy} step="stores" />
          <h2 className="fr-h2">{s.title}</h2>
          <p className="fr-body">{s.sub}</p>
        </div>
        <Meter total={s.total} text={s.total_text} label={s.total_label} tiles={allTiles} found={localReads} />
      </div>
      {suggestions}
      <section className="fr-group" aria-label={s.stores_label}>
        <p className="fr-group-label">{s.stores_label}</p>
        <ul className="fr-stores" aria-label={s.title}>
          {storeTiles.map(tileFor)}
        </ul>
      </section>
      {privateBlock}
      <section className="fr-group" aria-label={s.devices_label}>
        <p className="fr-group-label">{s.devices_label}</p>
        <ul className="fr-stores" aria-label={s.devices_label}>
          {deviceTiles.map(tileFor)}
          <PairTile pair={o.pair} onPair={() => setPairing(true)} />
        </ul>
      </section>
      <section className="fr-group" aria-label={s.optional_label}>
        <p className="fr-group-label">{s.optional_label}</p>
        <PricesRow copy={s.prices} />
        <FileImportRow onChanged={onChanged} />
      </section>
      {flows.dialogs}
      {steamDialog}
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
              {s.continue_with}
              <Icon name="arrow-right" />
            </Button>
          </span>
        </span>
      </div>
      {pairing && <PairFlow onPaired={onChanged} onClose={() => setPairing(false)} />}
    </div>
  );
}
