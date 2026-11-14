import type { LastLogView } from "../bindings/LastLogView";
import type { LogSessionView } from "../bindings/LogSessionView";
import { Button } from "../components/Button";
import { CoverArt } from "../components/CoverArt";
import { t } from "../i18n/t";

export function LastLogRow({ last, busy, onSave }: { last: LastLogView; busy: boolean; onSave: () => void }) {
  return (
    <div className="dg-ql-last">
      <span className="dg-ql-cover">
        <CoverArt name={last.name} appid={last.appid} />
      </span>
      <span className="dg-ql-text">
        <span className="dg-ql-kicker">{t("Same as last time")}</span>
        <span className="dg-ql-name" dir="auto">{last.name}</span>
        <span className="dg-ql-sub">{t("{} · {} · {}", last.device, last.length_label, last.when_label)}</span>
      </span>
      <Button variant="secondary" size="sm" disabled={busy} aria-label={t("Save {} again, {} on {}", last.name, last.length_label, last.device)} onClick={onSave}>
        {t("Save")}
      </Button>
    </div>
  );
}

export function RecentStrip({ view, appid, onPick }: { view: LogSessionView; appid: string; onPick: (id: string) => void }) {
  const games = view.recent.flatMap((id) => view.games.find((g) => g.appid === id) ?? []);
  if (games.length === 0) return null;
  return (
    <div className="dg-ql-recent" role="group" aria-label={t("Recent games")}>
      {games.map((g) => (
        <button key={g.appid} type="button" className="dg-ql-game" aria-pressed={g.appid === appid} aria-label={g.name} title={g.name} onClick={() => onPick(g.appid)}>
          <span className="dg-ql-cover">
            <CoverArt name={g.name} appid={g.appid} />
          </span>
        </button>
      ))}
    </div>
  );
}
