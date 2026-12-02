import type { YearQuery } from "../../bindings/YearQuery";
import type { WindowView } from "../../bindings/WindowView";
import { Button } from "../../components/Button";
import { SegmentedControl } from "../../components/SegmentedControl";
import { Tabs } from "../../components/Tabs";
import { useDisplay } from "../../shell/display";
import { useLayout } from "../../shell/layoutContext";
import { usePhone } from "../../shell/usePhonePlatform";
import { tabs, type YearTabId } from "./yearTabs";
import { t } from "../../i18n/t";

export type { YearTabId };

export type YearBarProps = { tab: YearTabId; onTab: (tab: YearTabId) => void; query: YearQuery; window: WindowView; onPatch: (p: Partial<YearQuery>) => void; onRewinds: () => void };

export function Period({ query, onPatch }: Omit<YearBarProps, "tab" | "onTab" | "onRewinds">) {
  return (
    <div className="yr-period">
      <SegmentedControl
        label={t("Period")}
        value={query.window}
        onChange={(w) => onPatch({ window: w, month: 0, chapter: null, chapter_year: null })}
        options={[
          { value: "month", label: t("This month") },
          { value: "year", label: t("This year") },
          { value: "all", label: t("All time") },
        ]}
      />
    </div>
  );
}

export function YearBar({ tab, onTab, query, window, onPatch, onRewinds }: YearBarProps) {
  const { tv } = useDisplay();
  const { mobile } = useLayout();
  const phone = usePhone();
  return (
    <div className="yr-toolbar">
      <Tabs label={t("Stats sections")} items={tabs()} value={tab} onChange={onTab} padSkip={tv} />
      <div className="yr-toolbar-end">
        {!phone && <Period query={query} window={window} onPatch={onPatch} />}
        {!tv && !mobile && (
          <Button variant="secondary" icon="film-strip" onClick={onRewinds}>
            {t("Monthly recaps")}
          </Button>
        )}
      </div>
    </div>
  );
}
