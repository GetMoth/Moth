import type { BandStat } from "../../bindings/BandStat";
import { t } from "../../i18n/t";

/** The split bar and its legend, read-only: on a pad the band is not a stop, focus starts on the first cover. */
export function TvBand({ band }: { band: ReadonlyArray<BandStat> }) {
  return (
    <section className="lbtv-band" aria-label={t("Library summary")}>
      <div className="lb-split" aria-hidden="true">
        {band.some((x) => x.share > 0) && band.map((s) => (
          <span key={s.key} className="lb-split-seg" data-c={s.colour_key} style={{ flexGrow: Math.max(0.004, s.share) }} />
        ))}
      </div>
      <ul className="lbtv-band-legend">
        {band.map((s) => (
          <li key={s.key}>
            <span className="lb-swatch" data-c={s.colour_key} />
            {s.label}
            <b>{s.count_label}</b>
          </li>
        ))}
      </ul>
    </section>
  );
}
