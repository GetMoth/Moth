import type { CardStat } from "../../bindings/CardStat";

export function CardFoot({ stats }: { stats: CardStat[] }) {
  return (
    <div className="yr-card-foot">
      <div className="yr-card-stats">
        {stats.map((s) => (
          <div key={s.label} className="yr-card-stat">
            <span>{s.value}</span>
            <span>{s.label}</span>
            <span>{s.sub}</span>
          </div>
        ))}
      </div>
    </div>
  );
}
