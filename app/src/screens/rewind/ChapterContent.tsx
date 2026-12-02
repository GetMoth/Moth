import type { ComponentType } from "react";
import type { RewindChapter } from "../../bindings/RewindChapter";
import type { RewindView } from "../../bindings/RewindView";
import { Achievements } from "./chapters/Achievements";
import { AllTime } from "./chapters/AllTime";
import { Devices } from "./chapters/Devices";
import { End } from "./chapters/End";
import { Finished } from "./chapters/Finished";
import { Moments } from "./chapters/Moments";
import { Months } from "./chapters/Months";
import { Night } from "./chapters/Night";
import { NumberOne } from "./chapters/NumberOne";
import { Opening } from "./chapters/Opening";
import { Podium } from "./chapters/Podium";
import { Rhythm } from "./chapters/Rhythm";
import { Shelf } from "./chapters/Shelf";
import { Titles } from "./chapters/Titles";
import { UpNext } from "./chapters/UpNext";
import { YearOnYear } from "./chapters/YearOnYear";
import { Share } from "./share/Share";
import type { BodyKind, BodyProps } from "./types";

type Renderers = { [K in BodyKind]: ComponentType<BodyProps<K>> };

const RENDERERS: Renderers = {
  opening: Opening,
  number_one: NumberOne,
  podium: Podium,
  months: Months,
  night: Night,
  moments: Moments,
  rhythm: Rhythm,
  devices: Devices,
  shelf: Shelf,
  finished: Finished,
  achievements: Achievements,
  year_on_year: YearOnYear,
  all_time: AllTime,
  titles: Titles,
  up_next: UpNext,
  share: Share,
  end: End,
};

/** One chapter's body, picked by its `kind`. */
export function ChapterContent({ view, chapter }: { view: RewindView; chapter: RewindChapter }) {
  const Body = RENDERERS[chapter.body.kind] as ComponentType<BodyProps<BodyKind>>;
  return <Body view={view} chapter={chapter} body={chapter.body} />;
}
