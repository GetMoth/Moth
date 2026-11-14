import { PanelGrid } from "../../components/PanelGrid";
import type { TimeView } from "../../bindings/TimeView";
import { HeatChart } from "./HeatChart";
import { HourClock } from "./HourClock";
import { LengthBar } from "./LengthBar";
import { MonthsChart } from "./MonthsChart";
import { RunningChart } from "./RunningChart";
import { usePhone } from "../../shell/usePhonePlatform";
import { WeekBars } from "./WeekBars";
import { WeekCircles } from "./WeekCircles";
import { Devices } from "./PlatformsParts";
import { t } from "../../i18n/t";

export function TimeTab({ time }: { time: TimeView }) {
  const { before_moth: before, heat, running, months, hours, week, lengths, devices } = time;
  const phone = usePhone();
  return (
    <div className="yr-tab">
      {before && (
        <p className="yr-before">
          <b className="yr-mono">{before.hours_label}</b>
          <span>{t("Before Moth")}</span>
          <span className="yr-before-note">{before.note}</span>
        </p>
      )}
      <PanelGrid tab="time">
        {heat && <HeatChart heat={heat} />}
        {running && <RunningChart chart={running} />}
        {months && <MonthsChart chart={months} />}
        {hours && <HourClock chart={hours} />}
        {week && (phone ? <WeekCircles chart={week} /> : <WeekBars chart={week} />)}
        {devices && <Devices chart={devices} />}
        {lengths && <LengthBar chart={lengths} />}
      </PanelGrid>
    </div>
  );
}
