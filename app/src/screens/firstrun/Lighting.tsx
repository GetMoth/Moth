import { useMemo, useRef, useState, type CSSProperties } from "react";
import { brandColor } from "../../brand/brands";
import { BrandLogo } from "../../components/BrandLogo";
import type { FirstRunCopy } from "../../bindings/FirstRunCopy";
import type { FirstRunView } from "../../bindings/FirstRunView";
import { Button } from "../../components/Button";
import { CoverArt } from "../../components/CoverArt";
import { Icon } from "../../components/Icon";
import { Dust, MothSwarm } from "../../fx";
import { useNarrow } from "../rewind/share/useNarrow";
import { CounterLine } from "./Count";
import { CoverWall } from "./CoverField";
import { coverFilter, heroOf, inField, lightingFit, placeStable, shelfHeight, wallView } from "./fieldLayout";
import { ImportBar } from "./ImportBar";
import { useBoxesOver } from "./useBoxesOver";
import { useFootFit } from "./useFootFit";
import { useWindowSize } from "./useWindowSize";
import { Dots } from "./parts";
import { useFocusOnEnter } from "./useLocalProfile";

export type LightingProps = { copy: FirstRunCopy; view: FirstRunView; onBack: () => void; onNext: () => void };

const SHELF_TALLEST = 330;
const SHELF_TALLEST_NARROW = 120;
const NARROW = 900;
/** The text, chips and buttons over the wall, which the hero keeps clear of; when it cannot, it would rather pass under the chips. */
const OVER_WALL = ".fr-lhead, .fr-counters, .fr-sprogress, .fr-lactions";
const CHIP_WEIGHT = 0.25;
const overWeight = (el: HTMLElement) => (el.classList.contains("fr-sprogress") ? CHIP_WEIGHT : 1);

function Shelf({ view }: { view: FirstRunView }) {
  const narrow = useNarrow(NARROW);
  const covers = view.lighting?.covers ?? [];
  const hero = heroOf(covers);
  const top = covers[0]?.hours ?? 0;
  return (
    <div className="fr-shelf">
      {covers.map((c, i) => {
        const h = shelfHeight(c.hours, top, narrow ? SHELF_TALLEST_NARROW : SHELF_TALLEST);
        return (
          <figure key={c.appid} className="fr-shelf-item" style={{ animationDelay: `${i * 120}ms` }}>
            <span className="fr-shelf-cover" data-hero={c === hero || undefined} style={{ width: Math.round((h * 2) / 3), height: h }}>
              {c === hero && <MothSwarm n={12} size={1.5} pad={40} behind over />}
              <span className="fr-shelf-art" data-lit={c.lit}>
                <CoverArt name={c.name} appid={c.appid} filter={coverFilter(c)} />
              </span>
            </span>
            <figcaption data-lit={c.lit}>{c.hours_label}</figcaption>
          </figure>
        );
      })}
    </div>
  );
}

/**
 * Frame 1d, and 1m for a tiny library. Brightness is the view's; the most played game is the one lit element and the moths
 * circle it. The counters count up and carry on in place as the import sends progress.
 */
export function Lighting({ copy, view, onBack, onNext }: LightingProps) {
  const l = view.lighting;
  const tiny = view.case === "tiny";
  const all = l?.covers;
  const [placed, setPlaced] = useState<readonly string[]>([]);
  const { w, h } = useWindowSize();
  const rtl = typeof document !== "undefined" && document.documentElement.dir === "rtl";
  const frame = useRef<HTMLDivElement>(null);
  const over = useBoxesOver(frame, OVER_WALL, w, h, !!l && !tiny, overWeight);
  const spot = useMemo(() => wallView(all?.length ?? 0, w, h, rtl, over), [all?.length, w, h, rtl, over]);
  const ordered = useMemo(() => placeStable(placed, all ?? [], spot.heroAt, spot.shown), [placed, all, spot]);
  if (ordered.length !== placed.length || ordered.some((c, i) => c.appid !== placed[i])) setPlaced(ordered.map((c) => c.appid));
  const covers = useMemo(() => inField(ordered), [ordered]);
  const hero = heroOf(all ?? [])?.appid ?? null;
  const foot = useRef<HTMLDivElement>(null);
  const lang = typeof document === "undefined" ? "" : document.documentElement.lang;
  const fit = useFootFit(foot, lightingFit(w, h), w, h, lang, !!l);
  const primary = useFocusOnEnter<HTMLButtonElement>();
  if (!l) return null;

  return (
    <>
      {tiny ? (
        <>
          <Dust n={30} />
          <Shelf view={view} />
        </>
      ) : (
        <div className="fr-lwrap" ref={frame}>
          <CoverWall covers={covers} hero={hero} />
        </div>
      )}
      <div className="fr-lhead" data-fit={fit}>
        <Dots copy={copy} step="lighting" />
        <h2 className="fr-h2 fr-rise">{l.title}</h2>
        {l.shown_note && <span className="fr-shown">{l.shown_note}</span>}
        {!tiny && <ImportBar bar={l.progress} />}
      </div>
      <div className="fr-lfoot" data-fit={fit} ref={foot}>
        <div className="fr-counters">
          {l.counters.map((c, i) => (
            <CounterLine key={i} counter={c} />
          ))}
        </div>
        <div className="fr-lside">
          <div className="fr-sprogress">
            {l.stores.map((st) => (
              <span key={st.id} className="fr-sp" data-store={st.id} data-state={st.state} style={{ "--brand": brandColor(st.id) } as CSSProperties}>
                <BrandLogo id={st.id} size={14} color="var(--brand)" />
                {st.label}
              </span>
            ))}
          </div>
          <div className="fr-lactions">
            <Button variant="ghost" className="fr-quiet fr-back" onClick={onBack}>
              {view.stores.back_label}
            </Button>
            <Button ref={primary} variant="primary" className="fr-primary fr-primary-sm" disabled={!l.can_see} onClick={onNext}>
              {l.see_label}
              <Icon name="arrow-right" />
            </Button>
          </div>
        </div>
      </div>
    </>
  );
}
