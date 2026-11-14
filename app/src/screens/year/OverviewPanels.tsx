import "../../styles/year-overview-time.css";
import type { Chapter } from "../../bindings/Chapter";
import { coverImage } from "../../components/coverImage";
import { usePanel } from "../../components/panelContext";
import { PanelHead } from "../../components/PanelParts";
import { ChapterNav, ChapterStory, Went, type MonthRewind } from "./ChapterPanel";
import { MonthPicker } from "./MonthPicker";
import type { OverviewTabProps } from "./OverviewTab";
import { ProgressStrip } from "./ProgressStrip";
import { t } from "../../i18n/t";

const progressSummary = (strip: NonNullable<OverviewTabProps["overview"]["progress"]>) => [strip.step_label, ...strip.stats.map((s) => `${s.value} ${s.label}`)].filter(Boolean).join(" · ");

export function DaysPanel({ overview, onChapter }: Pick<OverviewTabProps, "overview" | "onChapter">) {
  const panel = usePanel("ov_days", "l");
  return (
    <section className="yr-section pn yr-ov-days" aria-label={overview.heading} {...panel?.props}>
      <PanelHead panel={panel} title={overview.heading} />
      {overview.progress ? (
        <>
          <p className="pn-summary">{progressSummary(overview.progress)}</p>
          <div className="pn-more yr-ov-days-body">
            <ProgressStrip strip={overview.progress} onPick={onChapter} />
          </div>
        </>
      ) : (
        <>
          <p className="yr-lead">{overview.lead}</p>
          <div className="pn-more yr-ov-days-body">
            <MonthPicker months={overview.months} onPick={onChapter} />
          </div>
        </>
      )}
    </section>
  );
}

export function StoryPanel({ chapter, rewind, onChapter, onOpen }: { chapter: Chapter; rewind: MonthRewind | null; onChapter: OverviewTabProps["onChapter"]; onOpen: OverviewTabProps["onOpen"] }) {
  const panel = usePanel("ov_chapter", "m");
  const hero = chapter.hero;
  return (
    <section className="yr-section pn yr-ov-story" aria-label={chapter.kicker} {...panel?.props}>
      <div className="yr-chapter-bg" aria-hidden="true" style={{ backgroundImage: hero ? coverImage(hero.name, hero.appid) : "none" }} />
      <PanelHead panel={panel} title={chapter.kicker}>
        <ChapterNav chapter={chapter} onMonth={onChapter} />
      </PanelHead>
      <ChapterStory chapter={chapter} rewind={rewind} hideStats={chapter.stats_repeat_card} onOpen={onOpen} />
    </section>
  );
}

export function WentPanel({ chapter, onOpen }: { chapter: Chapter; onOpen: OverviewTabProps["onOpen"] }) {
  const title = chapter.month === 0 ? t("Where the year went") : t("Where the month went");
  const panel = usePanel("ov_went", "m");
  return (
    <section className="yr-section pn yr-ov-went" aria-label={title} {...panel?.props}>
      <PanelHead panel={panel} title={title} />
      {chapter.games[0] && (
        <p className="pn-summary">
          {chapter.games[0].name}, {chapter.games[0].hours_label} · {chapter.games[0].share_label}
        </p>
      )}
      <Went games={chapter.games} className="pn-more" onOpen={onOpen} />
    </section>
  );
}
