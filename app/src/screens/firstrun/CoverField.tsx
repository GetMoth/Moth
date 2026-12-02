import { CoverArt } from "../../components/CoverArt";
import { MothSwarm } from "../../fx";
import type { FirstRunCoverLight } from "../../bindings/FirstRunCoverLight";
import { coverFilter } from "./fieldLayout";

export type CoverFieldProps = { covers: readonly FirstRunCoverLight[]; hero?: string | null; className?: string; step?: number };

/** One cover of the field; the hero keeps the single swarm behind it. */
export function FieldCover({ cover, hero, delay }: { cover: FirstRunCoverLight; hero: boolean; delay: number }) {
  return (
    <span className="fr-cv" data-hero={hero || undefined} data-lit={cover.lit} style={{ animationDelay: `${delay}ms` }}>
      {hero && (
        <>
          <span className="fr-cv-glow" aria-hidden="true" />
          <MothSwarm n={11} size={1.4} pad={34} behind over />
        </>
      )}
      <span className="fr-cv-art">
        <CoverArt name={cover.name} appid={cover.appid} filter={coverFilter(cover)} />
      </span>
    </span>
  );
}

/** The tilted field the import fills: covers arrive in order, lit by hours, unstarted ones stay dim. */
export function CoverField({ covers, hero = null, className, step = 14 }: CoverFieldProps) {
  return (
    <div className={className ?? "fr-grid"} aria-hidden="true">
      {covers.map((c, i) => (
        <FieldCover key={c.appid} cover={c} hero={c.appid === hero} delay={Math.min(i * step, 900)} />
      ))}
    </div>
  );
}
