import type { FirstRunImportBar } from "../../bindings/FirstRunImportBar";

/** The import's real progress under the lighting title: a moving band while games are read, then a bar filling as covers are stored. */
export function ImportBar({ bar }: { bar: FirstRunImportBar }) {
  const known = bar.state !== "reading";
  const share = bar.state === "done" ? 100 : bar.total > 0 ? (100 * bar.stored) / bar.total : 0;
  const [before, count, after] = bar.label_parts;
  return (
    <div
      className="fr-ibar"
      data-state={bar.state}
      role="progressbar"
      aria-label={bar.name}
      aria-valuetext={bar.label}
      aria-valuemin={known ? 0 : undefined}
      aria-valuemax={known ? bar.total : undefined}
      aria-valuenow={known ? bar.stored : undefined}
    >
      <span className="fr-ibar-text">
        {count === undefined ? (
          <span>{bar.label}</span>
        ) : (
          <span>
            {before}
            <b>{count}</b>
            {after}
          </span>
        )}
        {bar.percent_label && <span className="fr-ibar-pct">{bar.percent_label}</span>}
      </span>
      <span className="fr-ibar-track" aria-hidden="true">
        <i style={known ? { width: `${share}%` } : undefined} />
      </span>
    </div>
  );
}
