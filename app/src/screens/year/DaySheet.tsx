import { useCallback, useEffect, useState } from "react";
import { useApi } from "../../api";
import type { DayLog } from "../../bindings/DayLog";
import type { YearSessionEdit } from "../../bindings/YearSessionEdit";
import { Button } from "../../components/Button";
import { SideSheet } from "../../components/SideSheet";
import { useLayer, useShell } from "../../shell/context";
import { messageOf, useUndoable } from "../../shell/useUndoable";
import { Timeline } from "./Timeline";
import { t } from "../../i18n/t";

/** A day dot on Stats › Day by day opens this: that day's sessions as Stats › Sessions shows them, with the same edits. */
export function DaySheet({ date, label, onClose }: { date: string; label: string; onClose: () => void }) {
  useLayer("sheet", true, onClose);
  const api = useApi();
  const shell = useShell();
  const undoable = useUndoable();
  const [day, setDay] = useState<DayLog | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { revision } = shell;
  const load = useCallback(
    () =>
      api.getDaySessions(date).then(
        (d) => (setDay(d), setError(null)),
        (e: unknown) => setError(messageOf(e)),
      ),
    [api, date],
  );
  useEffect(() => void load(), [load, revision]);
  const change = useCallback(
    async (edit: YearSessionEdit) => {
      const done = await undoable(() => api.editYearSession(edit));
      if (done) await load();
      return done !== null;
    },
    [api, load, undoable],
  );
  const open = (appid: string) => {
    onClose();
    shell.openGame(appid);
  };
  return (
    <SideSheet label={t("Sessions on {}", label)} onClose={onClose}>
      <h2 className="ss-sheet-title">{t("Sessions")}</h2>
      {error && <p role="alert" className="st-row-sub">{error}</p>}
      {day && <Timeline days={day.items.length ? [day] : []} empty={day.items.length ? null : t("No play on this day.")} change={change} onOpen={open} />}
      <div className="cd-pair">
        <Button variant="secondary" icon="plus" onClick={() => shell.openDialog({ kind: "log" })}>
          {t("Log missed play")}
        </Button>
        <Button variant="ghost" onClick={onClose}>
          {t("Close")}
        </Button>
      </div>
    </SideSheet>
  );
}
