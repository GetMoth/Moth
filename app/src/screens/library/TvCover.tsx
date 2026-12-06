import { memo } from "react";
import type { LibraryTile } from "../../bindings/LibraryTile";
import { CoverArt } from "../../components/CoverArt";
import { Icon } from "../../components/Icon";
import { LIVE_RING, glowStyle } from "../../components/glowStyle";
import { t } from "../../i18n/t";
import { SharedTag } from "./SharedTag";

export type CoverInfo = Pick<LibraryTile, "appid" | "name" | "status" | "glow" | "live" | "meta" | "up_next_label" | "installed_label" | "family_shared">;

export type TvCoverProps = {
  cover: CoverInfo;
  /** Focus key and the other stop attributes from `useStops`. */
  attrs: Record<string, string | undefined>;
  /** Select mode: ticked or not. `null` outside select mode. */
  selected: boolean | null;
  /** Up next's place number on the cover, as the Up next shelf draws it. */
  position?: boolean;
  onActivate: (appid: string) => void;
};

/** One cover as the TV frames draw it: art, a tick box in select mode, and its name and meta (always in the grid, under the focused cover on a shelf). */
export const TvCover = memo(function TvCover({ cover, attrs, selected, position = false, onActivate }: TvCoverProps) {
  const lit = glowStyle(cover.glow);
  return (
    <div className="lbtv-item" data-live={cover.live || undefined} data-dim={cover.status === "never" || undefined} data-selected={selected ?? undefined}>
      <button
        type="button"
        className="lbtv-cover"
        aria-label={position && cover.up_next_label ? t("{}, queue position {}", cover.name, cover.up_next_label) : cover.name}
        aria-pressed={selected ?? undefined}
        {...attrs}
        style={{ boxShadow: cover.live ? LIVE_RING : lit.ring }}
        onClick={() => onActivate(cover.appid)}
      >
        <CoverArt name={cover.name} appid={cover.appid} filter={cover.live ? "none" : lit.filter} />
        {position && cover.up_next_label && <span className="lbtv-pos">{cover.up_next_label}</span>}
        {cover.family_shared && <SharedTag chip />}
        {selected !== null && (
          <span className="lbtv-box" data-on={selected} aria-hidden="true">
            {selected && <Icon name="check" />}
          </span>
        )}
      </button>
      <span className="lbtv-text">
        <span className="lbtv-name">{cover.name}</span>
        <span className="lbtv-meta">{cover.meta}</span>
      </span>
    </div>
  );
});
