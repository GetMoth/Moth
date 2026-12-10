import type { BandStat } from "../../bindings/BandStat";
import { InstalledBadge } from "./InstalledBadge";
import { t } from "../../i18n/t";

type BandProps = { band: ReadonlyArray<BandStat>; installed: BandStat; onPick: (key: string) => void };

/** The split bar and stats are a partition of statuses; "installed" is an overlay, so it sits apart from them. */
export function Band({ band, installed, onPick }: BandProps) {
  return (
    <section className="lb-band pn" aria-label={t("Library summary")}>
      <div className="pn-head">
        <h2 className="pn-title">{t("Summary")}</h2>
      </div>
      <div className="lb-split" aria-hidden="true">
        {band.some((x) => x.share > 0) && band.map((s) => (
          <span key={s.key} className="lb-split-seg" data-c={s.colour_key} title={`${s.label} · ${s.count_label}`} style={{ flexGrow: Math.max(0.004, s.share) }} />
        ))}
      </div>
      <div className="lb-stats">
        {band.map((s) => (
          <button key={s.key} type="button" className="lb-stat" onClick={() => onPick(s.key)}>
            <span className="lb-stat-label">
              <span className="lb-swatch" data-c={s.colour_key} />
              {s.label}
            </span>
            <span className="lb-stat-n">{s.count_label}</span>
            <span className="lb-stat-share">{s.share_label}</span>
          </button>
        ))}
      </div>
      <button type="button" className="lb-installed-stat" onClick={() => onPick(installed.key)}>
        <InstalledBadge />
        <span>{installed.label}</span>
        <span className="lb-installed-n">{installed.count_label}</span>
        <span className="lb-installed-share">{installed.share_label}</span>
      </button>
    </section>
  );
}
