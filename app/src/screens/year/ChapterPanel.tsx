import { PanelCut } from "../../components/PanelParts";
import type { Chapter } from "../../bindings/Chapter";
import type { ChapterGame } from "../../bindings/ChapterGame";
import type { CoverRef } from "../../bindings/CoverRef";
import { Button } from "../../components/Button";
import { coverImage } from "../../components/coverImage";
import { Icon } from "../../components/Icon";
import type { MonthCell } from "../../bindings/MonthCell";
import { Art } from "./Art";
import { MonthPicker } from "./MonthPicker";
import type { ProgressStrip as Strip } from "../../bindings/ProgressStrip";
import { ProgressStrip } from "./ProgressStrip";
import { t } from "../../i18n/t";

export type MonthRewind = { label: string; onPlay: () => void };

export type ChapterPanelProps = { months: MonthCell[]; progress?: Strip | null; chapter: Chapter; rewind?: MonthRewind | null; onMonth: (month: number, year?: number) => void; onOpen: (appid: string) => void };

export function ChapterNav({ chapter, onMonth }: Pick<ChapterPanelProps, "chapter" | "onMonth">) {
  const { prev, next } = chapter;
  const year = chapter.month === 0;
  return (
    <div className="yr-chapter-nav">
      <Button variant="ghost" size="sm" disabled={!prev} aria-label={year ? (prev ? t("Previous year, {}", prev.label) : t("Previous year")) : prev ? t("Previous month, {}", prev.label) : t("Previous month")} onClick={() => prev && onMonth(prev.month, prev.year)}>
        <Icon name="caret-left" />
        {prev?.label}
      </Button>
      <Button variant="ghost" size="sm" disabled={!next} aria-label={year ? (next ? t("Next year, {}", next.label) : t("Next year")) : next ? t("Next month, {}", next.label) : t("Next month")} onClick={() => next && onMonth(next.month, next.year)}>
        {next?.label}
        <Icon name="caret-right" />
      </Button>
    </div>
  );
}

function Line({ chapter }: { chapter: Chapter }) {
  return (
    <p className="yr-chapter-line">
      {chapter.line.map((p, i) => (
        <span key={i} className={p.mono ? "yr-mono" : undefined}>
          {p.text}
        </span>
      ))}
    </p>
  );
}

function Covers({ icon, label, list, tone, onOpen }: { icon: string; label: string; list: CoverRef[]; tone: "finished" | "started"; onOpen: (appid: string) => void }) {
  if (!list.length) return null;
  return (
    <div className="yr-covers">
      <span>
        <Icon name={icon} />
        {label}
      </span>
      <div>
        {list.map((c) => (
          <Art key={c.appid} appid={c.appid} name={c.name} className={`yr-cover-${tone}`} onOpen={() => onOpen(c.appid)} />
        ))}
      </div>
    </div>
  );
}

export function Went({ games, unit, className, onOpen }: { games: ChapterGame[]; unit?: "year" | "month"; className?: string; onOpen: (appid: string) => void }) {
  return (
    <>
    <div className={className ? `yr-went ${className}` : "yr-went"}>
      {unit && <span className="yr-went-h">{unit === "year" ? t("Where the year went") : t("Where the month went")}</span>}
      {games.map((g) => (
        <button key={g.appid} type="button" className="yr-went-row" onClick={() => onOpen(g.appid)}>
          <Art appid={g.appid} name={g.name} />
          <span className="yr-went-text">
            <span>
              <span>{g.name}</span>
              <span className="yr-mono">
                {g.hours_label} · {g.share_label}
              </span>
            </span>
            <span className="yr-went-bar" data-top={g.top}>
              <span style={{ width: `${(g.fraction * 100).toFixed(1)}%` }} />
            </span>
          </span>
        </button>
      ))}
    </div>
    <PanelCut />
    </>
  );
}

export function ChapterStory({ chapter, rewind, hideStats = false, onOpen }: Pick<ChapterPanelProps, "chapter" | "rewind" | "onOpen"> & { hideStats?: boolean }) {
  return (
    <>
      <h3 className="yr-chapter-title pn-more">{chapter.title}</h3>
      <Line chapter={chapter} />
      {!hideStats && (
        <div className="yr-chapter-stats pn-more">
          {chapter.stats.map((s) => (
            <div key={s.label}>
              <span>{s.value}</span>
              <span>{s.label}</span>
            </div>
          ))}
        </div>
      )}
      {rewind && (
        <div className="yr-chapter-rewind pn-more">
          <Button variant="secondary" size="sm" icon="play" onClick={rewind.onPlay}>
            {rewind.label}
          </Button>
        </div>
      )}
      <div className="yr-covers-row pn-more">
        <Covers icon="flag-checkered" label={t("Finished")} list={chapter.finished} tone="finished" onOpen={onOpen} />
        <Covers icon="sparkle" label={t("Started")} list={chapter.started} tone="started" onOpen={onOpen} />
      </div>
    </>
  );
}

export function ChapterPanel({ months, progress, chapter, rewind, onMonth, onOpen }: ChapterPanelProps) {
  const hero = chapter.hero;
  return (
    <div className="yr-chapter">
      <div className="yr-chapter-bg" aria-hidden="true" style={{ backgroundImage: hero ? coverImage(hero.name, hero.appid) : "none" }} />
      {progress ? <ProgressStrip strip={progress} onPick={onMonth} /> : <MonthPicker months={months} onPick={onMonth} />}
      <div className="yr-chapter-body">
        <div className="yr-chapter-main">
          <div className="yr-chapter-top">
            <span className="yr-chapter-kicker">{chapter.kicker}</span>
            <ChapterNav chapter={chapter} onMonth={onMonth} />
          </div>
          <ChapterStory chapter={chapter} rewind={rewind} onOpen={onOpen} />
        </div>
        <Went games={chapter.games} unit={chapter.month === 0 ? "year" : "month"} onOpen={onOpen} />
      </div>
    </div>
  );
}
