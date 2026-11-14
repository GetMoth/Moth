import { Button } from "../../components/Button";
import { usePanel } from "../../components/panelContext";
import { PanelBar, PanelHead } from "../../components/PanelParts";
import { useShell } from "../../shell/context";
import "../../styles/year.css";
import "../../styles/year-tabs.css";
import { Timeline } from "../year/Timeline";
import { Untracked } from "../year/Untracked";
import type { NightsData } from "./useNightsData";
import { t } from "../../i18n/t";

export function Nights({ data }: { data: NightsData }) {
  const panel = usePanel("tn_nights", "l");
  const shell = useShell();
  const sessions = data.view?.sessions;
  if (!sessions) return null;
  const { week } = sessions;
  return (
    <section aria-label={t("Last 7 nights")} className="tn-section pn tn-nights" {...panel?.props}>
      <PanelHead panel={panel} title={t("Last 7 nights")} />
      <PanelBar
        actions={
          <Button variant="ghost" icon="plus" onClick={() => shell.openDialog({ kind: "log" })}>
            {t("Add missed time")}
          </Button>
        }
      >
        <span>{week.range}</span>
        <span className="tn-nights-pager">
          <Button variant="ghost" iconOnly size="sm" icon="caret-left" aria-label={t("Previous week")} disabled={!week.has_prev} onClick={() => data.setWeek(week.offset + 1)} />
          <Button variant="ghost" iconOnly size="sm" icon="caret-right" aria-label={t("Next week")} disabled={!week.has_next} onClick={() => data.setWeek(week.offset - 1)} />
        </span>
      </PanelBar>
      <Untracked rows={sessions.untracked} onOpen={shell.openGame} />
      <Timeline key={data.week} days={sessions.days} empty={sessions.empty_note} change={data.edit} columns={week.columns} onOpen={shell.openGame} />
    </section>
  );
}
