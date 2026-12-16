import type { LatelyItem } from "../../bindings/LatelyItem";
import type { KeyGame } from "../../bindings/KeyGame";
import type { WeekTile } from "../../bindings/WeekTile";
import type { WeekView } from "../../bindings/WeekView";
import { Button } from "../../components/Button";
import { usePanel } from "../../components/panelContext";
import { PanelBar, PanelHead, PanelList } from "../../components/PanelParts";
import { fractionsOf } from "./hours";
import { t } from "../../i18n/t";
import { ThemeFx } from "../../fx/PackEffect";

type Kind = "played" | "planned" | "free" | "empty";

const HEAD_ROOM = 82;
const PLANNED_HEIGHT = 45;

function tileKind(tile: WeekTile): Kind {
  if (tile.state === "free") return "free";
  if (tile.game && (tile.state === "played" || tile.state === "planned")) return tile.state;
  return "empty";
}

function hoursText(tile: WeekTile, kind: Kind): string {
  if (kind === "planned") return t("plan");
  if (kind === "free") return "";
  return tile.hours_label;
}

export type WeekActions = { onOpen: (appid: string) => void; onRemind: (tile: WeekTile) => void };

function Day({ tile, fraction, actions }: { tile: WeekTile; fraction: number | null; actions: WeekActions }) {
  const kind = tileKind(tile);
  const height = kind === "played" ? Math.max(6, (fraction ?? 0) * HEAD_ROOM) : kind === "planned" ? PLANNED_HEIGHT : 0;
  const fill = (
    <span className="tn-wk-fill" style={{ height: `${height.toFixed(1)}%` }}>
      {tile.today && kind === "played" && <ThemeFx slot="mark" n={6} size={1.1} pad={20} />}
    </span>
  );
  const game = tile.game;
  return (
    <div className="tn-wk-day" data-kind={kind} data-today={tile.today}>
      {game ? (
        <button type="button" className="tn-wk-col" aria-label={tile.tip} title={tile.tip} onClick={() => actions.onOpen(game.appid)}>
          {fill}
        </button>
      ) : (
        <span className="tn-wk-col" role="img" aria-label={tile.tip} title={tile.tip}>
          {fill}
        </span>
      )}
      <span className="tn-wk-dow" aria-hidden="true">
        {tile.weekday.slice(0, 1)}
      </span>
      <span className="tn-wk-hours" aria-hidden="true">
        {hoursText(tile, kind)}
      </span>
      {tile.can_remind && (
        <Button
          variant="ghost"
          iconOnly
          size="sm"
          icon="alarm" iconFill={tile.reminder}
          aria-label={t("Remind me on {}", tile.weekday)}
          aria-pressed={tile.reminder}
          title={tile.reminder ? t("Reminder on. Click to turn it off.") : t("Remind me on {}", tile.weekday)}
          className="tn-bell"
          onClick={() => actions.onRemind(tile)}
        />
      )}
    </div>
  );
}

function GoalStepper({ goal, onGoal }: { goal: NonNullable<WeekView["goal"]>; onGoal: (hours: number) => void }) {
  return (
    <span role="group" aria-label={t("Hours a week")} className="tn-goal">
      <span className="tn-goal-label">{t("Hours a week")}</span>
      <Button variant="ghost" iconOnly size="sm" icon="minus" aria-label={t("Fewer hours")} disabled={goal.hours <= goal.min} onClick={() => onGoal(goal.hours - 1)} />
      <span className="tn-goal-value">{goal.label}</span>
      <Button variant="ghost" iconOnly size="sm" icon="plus" aria-label={t("More hours")} disabled={goal.hours >= goal.max} onClick={() => onGoal(goal.hours + 1)} />
    </span>
  );
}

export type WeekProps = WeekActions & { week: WeekView; top?: ReadonlyArray<KeyGame> | null; lately?: ReadonlyArray<LatelyItem>; onGoal: (hours: number) => void };

export function Week({ week, top, lately = [], onGoal, ...actions }: WeekProps) {
  const panel = usePanel("tn_week", "m");
  const fractions = fractionsOf(week.tiles.map((tile) => (tileKind(tile) === "played" ? tile.hours_label : "")));
  const games = top ?? [];
  const shares = fractionsOf(games.map((g) => g.hours_label));
  return (
    <section aria-label={t("This week")} className="tn-section pn tn-week" {...panel?.props}>
      <PanelHead panel={panel} title={t("This week")} />
      <PanelBar>
        <span>{week.range_label}</span>
        {week.goal ? <GoalStepper goal={week.goal} onGoal={onGoal} /> : <span>{week.of_label}</span>}
      </PanelBar>
      <div className="tn-wk">
        <div className="tn-wk-total">
          <span className="tn-wk-figure">{week.total_label}</span>
          <span className="tn-total-vs" data-up={week.vs_last_hours >= 0}>
            {week.vs_last_label}
          </span>
        </div>
        <div className="tn-wk-bars">
          {week.tiles.map((tile, i) => (
            <Day key={tile.date} tile={tile} fraction={fractions[i] ?? null} actions={actions} />
          ))}
        </div>
        <p className="tn-wk-note">{week.note}</p>
      </div>
      <div className="tn-wk-lists pn-extra">
      <PanelList
        title={t("Top games this week")}
        max={panel?.more ? 6 : 3}
        rows={games.map((g, i) => ({ key: g.appid, name: g.name, value: g.hours_label, appid: g.appid, fraction: games.length > 1 ? (shares[i] ?? null) : null, onOpen: () => actions.onOpen(g.appid) }))}
      />
      <PanelList title={t("Also played lately")} max={panel?.more ? 6 : 2} rows={lately.map((g) => ({ key: g.appid, name: g.name, value: g.hours_label, appid: g.appid, onOpen: () => actions.onOpen(g.appid) }))} />
      </div>
    </section>
  );
}
