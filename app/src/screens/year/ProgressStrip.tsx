import { PanelCut } from "../../components/PanelParts";
import { useState, type CSSProperties, type KeyboardEvent } from "react";
import type { CoverRef } from "../../bindings/CoverRef";
import type { ProgressGroup } from "../../bindings/ProgressGroup";
import type { ProgressStrip as Strip } from "../../bindings/ProgressStrip";
import type { SameTop as Same } from "../../bindings/SameTop";
import type { ProgressUnit } from "../../bindings/ProgressUnit";
import type { ProgressZoom } from "../../bindings/ProgressZoom";
import { coverImage } from "../../components/coverImage";
import { Deferred } from "../../shell/Deferred";
import { DaySheet } from "./DaySheet";
import { t } from "../../i18n/t";

export type ProgressStripProps = { strip: Strip; onPick: (month: number, year?: number) => void };

const LIST_ROWS = 6;

const chartLabel = (kind: Strip["kind"]) => (kind === "days" ? t("Days") : kind === "weeks" ? t("Weeks") : t("Months"));

type Mode = "solo" | "label" | "mid" | "dense";

function modeOf(n: number): Mode {
  if (n === 1) return "solo";
  if (n <= 12) return "label";
  return n <= 31 ? "mid" : "dense";
}

const pct = (f: number, min = 0) => `${Math.max(min, Math.round(Math.min(1, Math.max(0, f)) * 100))}%`;

function Cover({ cover, className }: { cover: CoverRef | null; className: string }) {
  return <i className={className} aria-hidden="true" style={{ backgroundImage: cover ? coverImage(cover.name, cover.appid) : "none" }} />;
}

function Zoom({ zoom }: { zoom: ProgressZoom }) {
  if (zoom.spans.length || zoom.ticks.length) {
    return (
      <span className="yp-zoom" aria-hidden="true">
        <span className="yp-tl">
          {zoom.spans.map((s, i) => (
            <i key={i} style={{ insetInlineStart: pct(s.from), width: pct(s.width, 1) }} />
          ))}
        </span>
        <span className="yp-ticks">
          {zoom.ticks.map((tick) => (
            <span key={tick}>{tick}</span>
          ))}
        </span>
      </span>
    );
  }
  const sparse = zoom.bars.length > 7;
  return (
    <span className="yp-zoom" aria-hidden="true">
      <span className="yp-zb">
        {zoom.bars.map((b, i) => (
          <span key={b.label} className="yp-zbar" data-now={b.now}>
            <span>
              <i style={{ height: pct(b.fraction, 3) }} />
            </span>
            <b>{!sparse || i % 5 === 0 || i === zoom.bars.length - 1 ? b.label : ""}</b>
          </span>
        ))}
      </span>
    </span>
  );
}

function Solo({ unit, zoom }: { unit: ProgressUnit; zoom: ProgressZoom | null }) {
  return (
    <div className="yp-card" data-now={unit.now} aria-label={unit.aria} role="group">
      <Cover cover={unit.top} className="yp-card-cover" />
      <span className="yp-card-label">{unit.label}</span>
      <span className="yp-card-hours">{unit.hours_label}</span>
      {unit.top && <span className="yp-card-name">{unit.top.name}</span>}
      {zoom && <Zoom zoom={zoom} />}
    </div>
  );
}

/** Opens a day's sheet; `tab` is the one day dot in the Tab order (today's, else the strip's last). */
type DayPick = { open: (unit: ProgressUnit) => void; tab: string | null };

function Column({ unit, mode, dots, day: pick }: { unit: ProgressUnit; mode: Mode; dots: boolean; day: DayPick }) {
  const value = unit.now || mode === "label";
  const Tag = dots && unit.date ? "button" : "span";
  const day = Tag === "button" ? { type: "button" as const, "aria-haspopup": "dialog" as const, tabIndex: unit.date === pick.tab ? 0 : -1, "data-day": unit.date ?? undefined, onClick: () => pick.open(unit) } : { role: "img" };
  return (
    <Tag className="yp-col" {...day} aria-label={unit.aria} data-now={unit.now} data-best={unit.best} title={unit.aria} style={{ "--h": pct(unit.fraction, 2) } as CSSProperties}>
      {dots ? (
        <span className="yp-dotw">
          {value && <em className="yp-val">{unit.hours_label}</em>}
          <span className="yp-dot" style={{ opacity: 0.14 + 0.86 * unit.fraction }} />
        </span>
      ) : (
        <span className="yp-bar">
          {value && <em className="yp-val">{unit.hours_label}</em>}
          <i style={{ height: pct(unit.fraction, 2) }} />
        </span>
      )}
      {mode === "label" && (
        <>
          <span className="yp-col-label">{unit.label}</span>
          <Cover cover={unit.top} className="yp-col-cover" />
        </>
      )}
    </Tag>
  );
}

/** Left and right move between the day dots, Home and End jump to the ends; the strip is one Tab stop. */
function moveDay(e: KeyboardEvent<HTMLDivElement>) {
  const step = { ArrowRight: 1, ArrowLeft: -1, Home: -Infinity, End: Infinity }[e.key];
  if (step === undefined) return;
  const days = Array.from(e.currentTarget.querySelectorAll<HTMLButtonElement>("button[data-day]"));
  const at = days.indexOf(document.activeElement as HTMLButtonElement);
  if (at < 0) return;
  e.preventDefault();
  const rtl = getComputedStyle(e.currentTarget).direction === "rtl" && Number.isFinite(step) ? -1 : 1;
  const next = days[Math.min(days.length - 1, Math.max(0, at + step * rtl))];
  days.forEach((d) => (d.tabIndex = d === next ? 0 : -1));
  next?.focus();
}

function Group({ group, mode, dots, onPick, day }: { group: ProgressGroup; mode: Mode; dots: boolean; onPick: ProgressStripProps["onPick"]; day: DayPick }) {
  const body = (
    <>
      <span className="yp-cols">
        {group.units.map((u) => (
          <Column key={u.label} unit={u} mode={mode} dots={dots} day={day} />
        ))}
      </span>
      <span className="yp-group-label">{group.label}</span>
    </>
  );
  return (
    <span className="yp-group" role="listitem" data-now={group.now} data-selected={group.selected} data-pickable={group.pickable} style={{ flexGrow: group.units.length }}>
      {body}
      {group.pickable && <button type="button" className="yp-pick" aria-pressed={group.selected} aria-label={`${group.label}, ${group.hours_label}`} onClick={() => onPick(group.month, group.year)} />}
    </span>
  );
}

function TopList({ strip }: { strip: Strip }) {
  const rows = strip.groups.filter((g) => g.top).slice(-LIST_ROWS).reverse();
  if (!rows.length) return null;
  return (
    <div className="yp-list">
      <span className="yp-list-title">{strip.list_title}</span>
      <div className="yp-rows">
        {rows.map((g) => (
          <div key={g.label} className="yp-row">
            <Cover cover={g.top} className="yp-row-cover" />
            <span className="yp-row-name">
              {g.label} · {g.top?.name}
            </span>
            <em>{g.top_hours_label}</em>
          </div>
        ))}
      </div>
      <PanelCut />
    </div>
  );
}

function SameTop({ same }: { same: Same }) {
  return (
    <div className="yp-same">
      <Cover cover={same.cover} className="yp-row-cover" />
      <span className="yp-row-name">{same.line}</span>
      <em>{same.hours_label}</em>
    </div>
  );
}

/**
 * The strip above the chapter: days of the month, weeks of the year or months of all time, only up to
 * today. One unit zooms in, up to twelve carry their value, name and top cover, more turn into a compact
 * chart with the top game per group listed below.
 */
export function ProgressStrip({ strip, onPick }: ProgressStripProps) {
  const units = strip.groups.flatMap((g) => g.units);
  const mode = modeOf(units.length);
  const dots = strip.kind === "days";
  const [day, setDay] = useState<ProgressUnit | null>(null);
  const dated = units.filter((u) => u.date);
  const pick: DayPick = { open: setDay, tab: (dated.find((u) => u.now) ?? dated.at(-1))?.date ?? null };
  return (
    <div className="yr-months-row yp-row">
      <div className="yp" data-mode={mode} data-count={units.length <= 5 ? "few" : "many"} data-chart={dots ? "dots" : "bars"}>
        <div className="yp-main">
          {mode === "solo" && units[0] ? (
            <Solo unit={units[0]} zoom={strip.zoom} />
          ) : (
            <>
              <div className="yp-chart" role="list" aria-label={chartLabel(strip.kind)} onKeyDown={dots ? moveDay : undefined}>
                {strip.groups.map((g) => (
                  <Group key={g.label} group={g} mode={mode} dots={dots} onPick={onPick} day={pick} />
                ))}
              </div>
              {(mode === "mid" || mode === "dense") && (strip.same_top ? <SameTop same={strip.same_top} /> : <TopList strip={strip} />)}
            </>
          )}
        </div>
        {(strip.progress !== null || strip.stats.length > 0) && (
          <div className="yp-rail">
            {strip.progress !== null && (
              <div className="yp-prog">
                <span className="yp-track" aria-hidden="true">
                  <i style={{ width: pct(strip.progress) }} />
                </span>
                <span>{strip.step_label}</span>
              </div>
            )}
            {strip.stats.map((s) => (
              <div key={s.label} className="yp-stat">
                <b>{s.value}</b>
                <span>{s.label}</span>
              </div>
            ))}
          </div>
        )}
      </div>
      {day?.date && (
        <Deferred>
          <DaySheet date={day.date} label={day.label} onClose={() => setDay(null)} />
        </Deferred>
      )}
    </div>
  );
}
