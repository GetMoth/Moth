import type { LibraryShelves } from "../../bindings/LibraryShelves";
import type { ShelfView } from "../../bindings/ShelfView";
import { Icon } from "../../components/Icon";
import { useStops } from "../../pad/useStops";
import { TvCover } from "./TvCover";

export type ShelvesProps = {
  shelves: LibraryShelves;
  selected: ReadonlySet<string>;
  selecting: boolean;
  onActivate: (appid: string) => void;
  onSeeAll: (shelf: ShelfView) => void;
};

/** The Library home on a TV (frame 1e): one sideways row per shelf. ← → and the focus rules live in `useShelfPad`; this only draws. */
export function Shelves({ shelves, selected, selecting, onActivate, onSeeAll }: ShelvesProps) {
  const stops = useStops();
  return (
    <>
      {shelves.shelves.map((shelf, s) => (
        <section key={shelf.key} className="lbtv-shelf" aria-label={shelf.title}>
          <div className="lbtv-shelf-head">
            <h2 className="lbtv-shelf-title" data-first={s === 0 || undefined}>
              {shelf.title}
            </h2>
            <span className="lbtv-shelf-count">{shelf.count}</span>
          </div>
          <div className="lbtv-row" data-nav-row={shelf.key}>
            {shelf.covers.map((c, i) => (
              <TvCover key={c.appid} cover={c} attrs={stops.stop("lib", c.appid, shelf.key, s === 0 && i === 0)} selected={selecting ? selected.has(c.appid) : null} position={shelf.key === "queue"} onActivate={onActivate} />
            ))}
            {shelf.see_all && (
              <button type="button" className="lbtv-seeall" {...(stops.tv ? { "data-focus-key": `lib:seeall:${shelf.key}` } : {})} onClick={() => onSeeAll(shelf)}>
                {shelf.see_all}
                <Icon name="arrow-right" />
              </button>
            )}
          </div>
        </section>
      ))}
    </>
  );
}
