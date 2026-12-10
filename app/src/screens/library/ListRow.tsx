import { TimeSource } from "../../components/TimeSource";
import { rimOf } from "./rim";
import { memo } from "react";
import type { LibraryTile } from "../../bindings/LibraryTile";
import { InstalledBadge } from "./InstalledBadge";
import { QuickStatus } from "./QuickStatus";
import { SelectBox, type TileProps } from "./TileCard";
import { CoverArt } from "../../components/CoverArt";
import { glowStyle } from "../../components/glowStyle";
import { useWarmCard } from "../card/useWarmCard";

function ListCover({ tile, onOpen }: { tile: LibraryTile; onOpen: () => void }) {
  const lit = glowStyle(tile.glow);
  return (
    <button type="button" className="lb-row-cover" aria-label={tile.name} onClick={onOpen} style={{ boxShadow: lit.ring }}>
      <CoverArt name={tile.name} appid={tile.appid} filter={tile.live ? undefined : lit.filter} width={240} />
    </button>
  );
}

export const ListRow = memo(function ListRow({ tile, selected, onOpen, onToggle }: TileProps) {
  const warm = useWarmCard(tile.appid);
  return (
    <div role="listitem" className="m-row lb-row" data-appid={tile.appid} data-rim={rimOf(tile)} {...warm}>
      <SelectBox className="m-reveal lb-row-select" name={tile.name} selected={selected} size={12} onToggle={() => onToggle(tile.appid)} />
      <ListCover tile={tile} onOpen={() => onOpen(tile.appid)} />
      <button type="button" className="lb-row-main" onClick={() => onOpen(tile.appid)}>
        <span className="lb-row-name" title={tile.name}>{tile.name}</span>
        <span className="lb-row-sub">{tile.sub}</span>
      </button>
      <span className="lb-row-status">
        {tile.installed_label && <InstalledBadge label={tile.installed_label} />}
        <QuickStatus tile={tile}>{tile.status_label}</QuickStatus>
      </span>
      <span className="lb-row-meta">
        <span>{tile.meta}</span>
        {tile.basis && <TimeSource basis={tile.basis} />}
      </span>
    </div>
  );
});
