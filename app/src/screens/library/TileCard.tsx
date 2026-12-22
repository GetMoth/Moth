import { TimeSource } from "../../components/TimeSource";
import { rimOf } from "./rim";
import { memo, useContext, useRef, useState } from "react";
import { useApi } from "../../api";
import type { LibraryTile } from "../../bindings/LibraryTile";
import { orderStores } from "../../brand/brands";
import { BrandLogo } from "../../components/BrandLogo";
import { Cover } from "../../components/Cover";
import { Icon } from "../../components/Icon";
import { StoreBar } from "../../components/StoreBar";
import { useToast } from "../../components/toast-context";
import { ShellContext } from "../../shell/context";
import { useDisplay } from "../../shell/display";
import { usePlayGame } from "../../shell/usePlayGame";
import { messageOf } from "../../shell/useUndoable";
import { VIEW_KEYS, forgetMatching, rememberView } from "../../shell/viewCache";
import { useWarmCard } from "../card/useWarmCard";
import { useLongPress } from "./useLongPress";
import { InstalledBadge } from "./InstalledBadge";
import { QuickStatus } from "./QuickStatus";
import { SharedTag } from "./SharedTag";
import { t } from "../../i18n/t";

export type TileProps = {
  tile: LibraryTile;
  selected: boolean;
  anySelected: boolean;
  onOpen: (appid: string) => void;
  onToggle: (appid: string) => void;
};

export function SelectBox({ name, selected, size, onToggle, className }: { name: string; selected: boolean; size: number; onToggle: () => void; className: string }) {
  return (
    <button type="button" className={className} aria-label={t("Select {}", name)} aria-pressed={selected} onClick={onToggle}>
      <Icon name="check" size={size} />
    </button>
  );
}

function CardQuickActions({ tile }: { tile: LibraryTile }) {
  const api = useApi();
  const toast = useToast();
  const shell = useContext(ShellContext);
  const playGame = usePlayGame();
  const queued = tile.up_next !== null;
  const playBusyRef = useRef(false);
  const queueBusyRef = useRef(false);
  const [playBusy, setPlayBusy] = useState(false);
  const [queueBusy, setQueueBusy] = useState(false);

  const onPlay = (e: React.MouseEvent) => {
    e.stopPropagation();
    if (playBusyRef.current) return;
    playBusyRef.current = true;
    setPlayBusy(true);
    void playGame(tile.appid, tile.name)
      .catch((err: unknown) => toast(messageOf(err)))
      .finally(() => {
        playBusyRef.current = false;
        setPlayBusy(false);
      });
  };

  const onQueue = (e: React.MouseEvent) => {
    e.stopPropagation();
    if (queueBusyRef.current) return;
    queueBusyRef.current = true;
    setQueueBusy(true);
    const next = !queued;
    void api
      .setUpNext(tile.appid, next)
      .then((change) => {
        rememberView(api, VIEW_KEYS.library, change.library, undefined, (shell?.revision ?? 0) + 1);
        forgetMatching(api, (k) => k === VIEW_KEYS.tonight);
        shell?.bumpRevision();
        toast(change.toast, {
          undo: () =>
            void api.undo(change.undo).then(
              () => {
                forgetMatching(api, (k) => k === VIEW_KEYS.library || k === VIEW_KEYS.tonight);
                shell?.bumpRevision();
              },
              (err: unknown) => toast(messageOf(err)),
            ),
        });
      })
      .catch((err: unknown) => toast(messageOf(err)))
      .finally(() => {
        queueBusyRef.current = false;
        setQueueBusy(false);
      });
  };

  return (
    <span className="lb-tile-acts">
      <button type="button" className="lb-tile-act lb-tile-act-play" aria-label={t("Play {}", tile.name)} title={t("Play")} disabled={playBusy} onClick={onPlay}>
        <Icon name="play" size={14} fill />
      </button>
      <button
        type="button"
        className="lb-tile-act"
        aria-label={queued ? t("Remove {} from queue", tile.name) : t("Add {} to queue", tile.name)}
        data-queued={queued || undefined}
        title={queued ? t("Remove from queue") : t("Add to queue")}
        disabled={queueBusy}
        onClick={onQueue}
      >
        <Icon name={queued ? "check" : "list-plus"} size={14} />
      </button>
    </span>
  );
}

export const TileCard = memo(function TileCard({ tile, selected, anySelected, onOpen, onToggle }: TileProps) {
  const warm = useWarmCard(tile.appid);
  const { tv } = useDisplay();
  const shell = useContext(ShellContext);
  const stores = orderStores(tile.stores);
  const press = useLongPress(() => !selected && onToggle(tile.appid));
  const showQuick = !tv && !anySelected && !selected && !tile.wishlist && !tile.not_game && !tile.hidden && shell !== null;
  return (
    <div className="lb-tile" data-appid={tile.appid} {...warm} {...press.handlers} onClickCapture={press.swallowClick} data-selecting={anySelected || selected} data-dim={tile.status === "never"} data-rim={rimOf(tile)}>
      <Cover name={tile.name} appid={tile.appid} glow={tile.glow} live={tile.live} hoverLift onClick={() => (anySelected ? onToggle(tile.appid) : onOpen(tile.appid))} liveSwarm="tile" thumb={480} overlay={showQuick ? <CardQuickActions tile={tile} /> : undefined} />
      <span className="lb-tile-top">
        {stores.length > 0 && (
          <span className="lb-stores" aria-hidden="true">
            {stores.map((s) => (
              <BrandLogo key={s} id={s} size={12} tile={20} tint={20} />
            ))}
          </span>
        )}
        {(tile.installed_label || tile.up_next_label || tile.family_shared) && (
          <span className="lb-flags">
            {tile.family_shared && <SharedTag />}
            {tile.installed_label && <InstalledBadge label={tile.installed_label} />}
            {tile.up_next_label && (
              <span className="lb-queue" title={t("Position in queue")}>
                {tile.up_next_label}
              </span>
            )}
          </span>
        )}
      </span>
      <StoreBar stores={stores} className="lb-store-bar" />
      {tile.family_shared && <SharedTag chip />}
      {tile.phone_play && (
        <span className="lb-phone" title={t("Played on your phone")}>
          <Icon name="device-mobile" size={10} />
          <span className="m-sr-only">{t("Played on your phone")}</span>
        </span>
      )}
      <SelectBox className="lb-select" name={tile.name} selected={selected} size={13} onToggle={() => onToggle(tile.appid)} />
      <div className="lb-tile-text">
        <span className="lb-tile-name">
          <QuickStatus tile={tile} />
          <span className="lb-name" title={tile.name}>{tile.name}</span>
        </span>
        <span className="lb-meta">{tile.meta}</span>
        {tile.basis && <TimeSource basis={tile.basis} />}
      </div>
    </div>
  );
});
