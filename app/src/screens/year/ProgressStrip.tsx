import { PanelCut } from "../../components/PanelParts";
import { useState, type CSSProperties, type KeyboardEvent, type MouseEvent } from "react";
import type { CoverRef } from "../../bindings/CoverRef";
import type { DayCalendar } from "../../bindings/DayCalendar";
import type { ProgressGroup } from "../../bindings/ProgressGroup";
import type { ProgressStrip as Strip } from "../../bindings/ProgressStrip";
import type { SameTop as Same } from "../../bindings/SameTop";
import type { ProgressUnit } from "../../bindings/ProgressUnit";
import type { ProgressZoom } from "../../bindings/ProgressZoom";
import { Button } from "../../components/Button";
import { coverImage } from "../../components/coverImage";
import { SideSheet } from "../../components/SideSheet";
import { useLayer } from "../../shell/context";
import { Deferred } from "../../shell/Deferred";
import { useMedia } from "../rewind/share/useMedia";
import { DaySheet } from "./DaySheet";
import { t } from "../../i18n/t";

export type ProgressStripProps = { strip: Strip; onPick: (month: number, year?: number) => void };

const LIST_ROWS = 6;

const PHONE = "(max-width: 559px)";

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

/** Left/Right walk the columns (Home/End jump to the ends); the strip is one Tab stop and focus shows the column's line. */
function walk(e: KeyboardEvent<HTMLElement>) {
  const step = { ArrowRight: 1, ArrowLeft: -1, Home: -Infinity, End: Infinity }[e.key];
  if (step === undefined) return;
  const columns = [...(e.currentTarget.closest(".yp-chart")?.querySelectorAll<HTMLElement>(".yp-col") ?? [])];
  const at = columns.indexOf(e.currentTarget);
  const flip = Number.isFinite(step) && getComputedStyle(e.currentTarget).direction === "rtl" ? -1 : 1;
  const next = columns[Math.min(columns.length - 1, Math.max(0, at + step * flip))];
  if (!next || next === e.currentTarget) return;
  e.preventDefault();
  e.stopPropagation();
  next.focus();
}

function Column({ unit, mode, dots, stop, spark, onPeek, onDay }: { unit: ProgressUnit; mode: Mode; dots: boolean; stop: boolean; spark: boolean; onPeek: (aria: string) => void; onDay: (unit: ProgressUnit) => void }) {
  const value = unit.now || mode === "label";
  const Tag = dots && unit.date && !spark ? "button" : "span";
  const day = spark
    ? {}
    : Tag === "button"
      ? { type: "button" as const, "aria-haspopup": "dialog" as const, "data-day": unit.date ?? undefined, onClick: (e: MouseEvent) => {
            e.stopPropagation();
            onPeek(unit.aria);
            onDay(unit);
          },
        }
      : { role: "img", onClick: () => onPeek(unit.aria) };
  return (
    <Tag className="yp-col" {...day} {...(spark ? {} : { tabIndex: stop ? 0 : -1, onFocus: () => onPeek(unit.aria), onKeyDown: walk, "aria-label": unit.aria, title: unit.aria })} data-now={unit.now} data-best={unit.best} style={{ "--h": pct(unit.fraction, 2) } as CSSProperties}>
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

function Group({ group, mode, dots, spark, onPick, stop, onPeek, onDay }: { group: ProgressGroup; mode: Mode; dots: boolean; spark: boolean; onPick: ProgressStripProps["onPick"]; stop: ProgressUnit | undefined; onPeek: (aria: string) => void; onDay: (unit: ProgressUnit) => void }) {
  const pickable = group.pickable && !spark;
  const body = (
    <>
      <span className="yp-cols" onClick={pickable ? () => onPick(group.month, group.year) : undefined}>
        {group.units.map((u) => (
          <Column key={u.label} unit={u} mode={mode} dots={dots} stop={u === stop} spark={spark} onPeek={onPeek} onDay={onDay} />
        ))}
      </span>
      <span className="yp-group-label">{group.label}</span>
    </>
  );
  return (
    <span className="yp-group" role={spark ? undefined : "listitem"} data-now={group.now} data-selected={group.selected} data-pickable={pickable} style={{ flexGrow: group.units.length }}>
      {body}
      {pickable && <button type="button" className="yp-pick" aria-pressed={group.selected} aria-label={`${group.label}, ${group.hours_label}`} onClick={() => onPick(group.month, group.year)} />}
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

/** Phone: the strip's days as a month calendar in the user's week; days with play are marked and carry their hours. A day opens its Day sheet. */
function DayPicker({ strip, calendar, onDay, onClose }: { strip: Strip; calendar: DayCalendar; onDay: (unit: ProgressUnit) => void; onClose: () => void }) {
  useLayer("sheet", true, onClose);
  const days = strip.groups.flatMap((g) => g.units).filter((u) => u.date);
  return (
    <SideSheet label={calendar.title} onClose={onClose}>
      <h2 className="ss-sheet-title">{calendar.title}</h2>
      <div className="yp-cal">
        {calendar.weekdays.map((w, i) => (
          <span key={i} className="yp-cal-wd" aria-hidden="true">
            {w}
          </span>
        ))}
        {calendar.lead > 0 && <span className="yp-cal-lead" style={{ gridColumn: `span ${calendar.lead}` }} aria-hidden="true" />}
        {days.map((u) => (
          <button key={u.date} type="button" className="yp-day" aria-haspopup="dialog" aria-label={u.aria} data-played={u.fraction > 0} data-now={u.now} onClick={() => onDay(u)}>
            <b>{u.short}</b>
            {u.fraction > 0 && <em>{u.hours_label}</em>}
          </button>
        ))}
      </div>
      <div className="cd-pair">
        <Button variant="ghost" onClick={onClose}>
          {t("Close")}
        </Button>
      </div>
    </SideSheet>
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
  const [peek, setPeek] = useState<string | null>(null);
  const [day, setDay] = useState<ProgressUnit | null>(null);
  const [picking, setPicking] = useState(false);
  const calendar = strip.calendar;
  const spark = useMedia(PHONE) && dots && !!calendar && units.some((u) => u.date);
  const seen = units.find((u) => u.aria === peek);
  const stop = seen ?? units.find((u) => u.now) ?? (dots ? units.filter((u) => u.date).at(-1) : undefined) ?? units[0];
  const peeked = seen?.aria ?? null;
  return (
    <div className="yr-months-row yp-row">
      <div className="yp" data-mode={mode} data-count={units.length <= 5 ? "few" : "many"} data-chart={dots ? "dots" : "bars"}>
        <div className="yp-main">
          {mode === "solo" && units[0] ? (
            <Solo unit={units[0]} zoom={strip.zoom} />
          ) : (
            <>
              {spark ? (
                <button type="button" className="yp-chart yp-spark" aria-label={chartLabel(strip.kind)} aria-haspopup="dialog" onClick={() => setPicking(true)}>
                  {strip.groups.map((g) => (
                    <Group key={g.label} group={g} mode={mode} dots={dots} spark onPick={onPick} stop={stop} onPeek={setPeek} onDay={setDay} />
                  ))}
                </button>
              ) : (
                <div className="yp-chart" role="list" aria-label={chartLabel(strip.kind)}>
                  {strip.groups.map((g) => (
                    <Group key={g.label} group={g} mode={mode} dots={dots} spark={false} onPick={onPick} stop={stop} onPeek={setPeek} onDay={setDay} />
                  ))}
                </div>
              )}
              {peeked && (
                <span className="yp-list-title" role="status">
                  {peeked}
                </span>
              )}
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
      {picking && calendar && (
        <DayPicker
          strip={strip}
          calendar={calendar}
          onClose={() => setPicking(false)}
          onDay={(u) => {
            setPicking(false);
            setDay(u);
          }}
        />
      )}
      {day?.date && (
        <Deferred>
          <DaySheet date={day.date} label={day.label} onClose={() => setDay(null)} />
        </Deferred>
      )}
    </div>
  );
}
