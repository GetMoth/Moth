import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useApi } from "../../api";
import { brandColor } from "../../brand/brands";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunSourceTile } from "../../bindings/FirstRunSourceTile";
import type { FirstRunView } from "../../bindings/FirstRunView";
import { BrandLogo } from "../../components/BrandLogo";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useToast } from "../../components/toast-context";
import { MothSwarm } from "../../fx";
import { messageOf } from "../../shell/useUndoable";
import { t } from "../../i18n/t";
import { Dots } from "./parts";
import { useScreenActions } from "./screenActions";
import { PairFlow } from "../pairing/PairFlow";
import { SourceStateBlock } from "./sourceFlows";
import { onLineAction, useController, useOnline, useSourceConnect } from "./sourceConnect";

export type SourcesProps = {
  copy: FirstRunCopy;
  view: FirstRunView;
  /** Suggestions the person said "Not now" to during this first run. */
  hidden: ReadonlySet<string>;
  onHide: (id: string) => void;
  onBack: () => void;
  onNext: () => void;
  onConnected: (store: string) => void;
  onChanged: () => void;
};

function Row({ tile, children }: { tile: FirstRunSourceTile; children: ReactNode }) {
  const style = { "--brand": brandColor(tile.id) } as CSSProperties;
  return (
    <li className="fr-source" data-source={tile.id} data-state={tile.state} style={style}>
      <span className="fr-tile-logo">
        <BrandLogo id={tile.id} size={20} color="currentColor" />
      </span>
      <span className="fr-source-text">
        <span className="fr-store-head">
          <span className="fr-tile-name">{tile.name}</span>
          {tile.experimental && <span className="m-unofficial">{t("Experimental")}</span>}
        </span>
        <span className="fr-store-reads">{tile.reads}</span>
        {tile.unofficial && tile.state === "not_connected" && <span className="fr-store-unofficial">{tile.unofficial}</span>}
      </span>
      {children}
    </li>
  );
}

/** v22 request 02, screen 2: itch.io, Xbox, PlayStation, Nintendo; the suggestions; the pairing card last. */
export function Sources({ copy, view, hidden, onHide, onBack, onNext, onConnected, onChanged }: SourcesProps) {
  const api = useApi();
  const toast = useToast();
  const online = useOnline();
  const controller = useController();
  const s = view.sources;
  const flows = useSourceConnect({ onConnected, onChanged });
  const [pairing, setPairing] = useState(false);
  const [busy, setBusy] = useState(false);
  const continueRef = useRef<HTMLButtonElement | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const first = s.tiles.find((tile) => tile.state === "not_connected")?.id;

  useEffect(() => {
    (rootRef.current?.querySelector<HTMLElement>("[data-first-connect]") ?? continueRef.current)?.focus({ preventScroll: true });
  }, []);
  useScreenActions({ primary: onNext, skip: onNext, swap: () => setPairing(true) });

  const useFolder = useCallback(() => {
    setBusy(true);
    api
      .syncUseDetectedFolder()
      .then(onChanged, (e: unknown) => toast(messageOf(e)))
      .finally(() => setBusy(false));
  }, [api, onChanged, toast]);

  const folder = s.folder && (s.folder.chosen || !hidden.has("folder")) ? s.folder : null;
  const nearby = s.nearby.filter((n) => !hidden.has(`nearby:${n.name}`));

  return (
    <div ref={rootRef} className="fr-col fr-col-sources">
      <Dots copy={copy} step="sources" />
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
      <div className="fr-sources-grid">
        <ul className="fr-sources" aria-label={s.title}>
          {s.tiles.map((tile) => (
            <Row key={tile.id} tile={tile}>
              <SourceStateBlock
                tile={tile}
                online={online}
                controller={controller}
                busy={flows.busy === tile.id}
                waiting={flows.waiting?.id === tile.id ? { id: tile.id, text: flows.waiting.login_window?.waiting ?? "", cancel: t("Cancel") } : null}
                blocked={flows.blocked.has(tile.id)}
                pairLabel={view.stores.pair_button}
                first={tile.id === first}
                onConnect={() => flows.connect(tile)}
                onDisconnect={() => flows.disconnect(tile)}
                onPair={() => setPairing(true)}
                onLine={(kind) => onLineAction(tile, kind, flows)}
                onWaitingCancel={flows.cancelWaiting}
                onTurnOff={(off) => flows.turnOff(tile, off)}
              />
            </Row>
          ))}
        </ul>
        <div className="fr-aside">
          {folder && (
            <section className="fr-suggest" aria-label={folder.title} data-testid="folder-suggestion">
              <Icon name="folder-simple" size={22} />
              <span className="fr-suggest-text">
                <strong>{folder.chosen ? folder.done : folder.title}</strong>
                {!folder.chosen && <span>{folder.sub}</span>}
              </span>
              {!folder.chosen && (
                <span className="fr-suggest-actions">
                  <Button variant="secondary" size="sm" disabled={busy} onClick={useFolder}>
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
          <section className="fr-pair" aria-label={s.pair.title}>
            <Icon name="devices" size={22} />
            <h3 className="fr-pair-title">{s.pair.title}</h3>
            <p className="fr-note">{s.pair.body}</p>
            <Button variant="secondary" size="sm" icon="qr-code" onClick={() => setPairing(true)}>
              {s.pair.show_code}
            </Button>
            <Button variant="secondary" size="sm" icon="keyboard" onClick={() => setPairing(true)}>
              {s.pair.enter_code}
            </Button>
          </section>
        </div>
      </div>
      {flows.dialogs}
      <div className="fr-actions fr-actions-stores">
        <Button variant="ghost" className="fr-quiet fr-back" onClick={onBack}>
          {s.back_label}
        </Button>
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
