import type { CSSProperties, KeyboardEvent } from "react";
import type { MonthCell } from "../../bindings/MonthCell";
import { coverImage } from "../../components/coverImage";
import { t, tp } from "../../i18n/t";

export type MonthPickerProps = { months: MonthCell[]; onPick: (month: number, year?: number) => void };

const STEP: Record<string, (i: number, n: number) => number> = {
  ArrowRight: (i) => i + 1,
  ArrowLeft: (i) => i - 1,
  Home: () => 0,
  End: (_i, n) => n - 1,
};

function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
  const step = STEP[e.key];
  if (!step) return;
  const tabs = [...e.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]')];
  const at = tabs.indexOf(document.activeElement as HTMLElement);
  const next = tabs[Math.min(tabs.length - 1, Math.max(0, step(at, tabs.length)))];
  if (!next || at < 0) return;
  e.preventDefault();
  next.focus();
}

const groupLabel = (kind: MonthCell["kind"]) => (kind === "month" ? t("Months") : kind === "week" ? t("Weeks") : t("Years"));

function Covers({ cell }: { cell: MonthCell }) {
  if (cell.top3.length === 0) return null;
  return (
    <span className="yr-cell-covers" aria-hidden="true">
      {cell.top3.map((g) => (
        <i key={g.appid} style={{ backgroundImage: coverImage(g.name, g.appid) }} />
      ))}
    </span>
  );
}

function CellBody({ cell }: { cell: MonthCell }) {
  const rich = cell.kind !== "month";
  const meta = [cell.games > 0 && tp(cell.games, "{} game", "{} games"), cell.sessions > 0 && tp(cell.sessions, "{} session", "{} sessions")].filter(Boolean).join(" · ");
  return (
    <>
      <span className="yr-month-art" aria-hidden="true" style={{ backgroundImage: cell.lit && cell.top ? coverImage(cell.top.name, cell.top.appid) : "none" }} />
      <span className="yr-month-name">{cell.label}</span>
      {cell.running && <span className="yr-month-now">{t("Now")}</span>}
      <span className="yr-month-hours">{cell.hours_label}</span>
      {rich && <Covers cell={cell} />}
      {rich && cell.top && <span className="yr-month-top">{cell.top.name}</span>}
      {rich && meta && <span className="yr-month-meta">{meta}</span>}
      {cell.kind === "year" && cell.peak_label && <span className="yr-month-meta">{t("Best night {}", cell.peak_label)}</span>}
      <span className="yr-month-bar" aria-hidden="true">
        <i style={{ width: `${(Math.min(1, Math.max(0, cell.fraction)) * 100).toFixed(0)}%` }} />
      </span>
    </>
  );
}

/**
 * The chapter panel's top strip, one cell design for all three windows: a month, a week of the shown month (display only, the chapter
 * below stays the month's) or a calendar year. Few cells grow into wide cards; a lit month shows its top game's cover whole.
 */
export function MonthPicker({ months, onPick }: MonthPickerProps) {
  const kind = months[0]?.kind ?? "month";
  const weeks = kind === "week";
  const common = { className: "yr-month", "data-kind": kind } as const;
  return (
    <div className="yr-months-row">
      <div className="yr-months" data-kind={kind} data-few={months.length <= 4 ? "true" : undefined} data-years={kind === "year" ? "true" : undefined} role={weeks ? "list" : "tablist"} aria-label={groupLabel(kind)} onKeyDown={weeks ? undefined : onKeyDown}>
        {months.map((m) => {
          const flags = { "data-best": m.best, "data-lit": m.lit, "data-empty": m.empty, "data-running": m.running, "data-partial": m.partial };
          const art = m.kind === "year" && m.top ? ({ "--yr-art": coverImage(m.top.name, m.top.appid) } as CSSProperties) : undefined;
          const key = `${m.year ?? ""}-${m.month}-${m.from}`;
          if (weeks) {
            return (
              <div key={key} role="listitem" aria-label={m.aria} title={m.peak_label ? t("Best night {}", m.peak_label) : m.range_label} {...common} {...flags}>
                <CellBody cell={m} />
              </div>
            );
          }
          return (
            <button key={key} type="button" role="tab" aria-selected={m.selected} aria-label={m.aria} aria-disabled={m.empty} tabIndex={m.empty ? -1 : undefined} title={m.range_label} style={art} onClick={() => !m.empty && onPick(m.month, m.year)} {...common} {...flags}>
              <CellBody cell={m} />
            </button>
          );
        })}
      </div>
    </div>
  );
}
