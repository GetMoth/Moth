import { useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { CardActions } from "../../bindings/CardActions";
import type { CardHeader } from "../../bindings/CardHeader";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Switch } from "../../components/Switch";
import { Deferred } from "../../shell/Deferred";
import { useDisplay } from "../../shell/display";
import { lazyNamed, openWhenLoaded } from "../../shell/lazyLoad";
import { useUndoable } from "../../shell/useUndoable";
import { MoreMenu } from "./MoreMenu";
import type { CardMutations } from "./useCardMutations";
import { t } from "../../i18n/t";

const GoalPicker = lazyNamed(() => import("../tonight/GoalPicker"), "GoalPicker");

type Props = { header: CardHeader; actions: CardActions; mutations: CardMutations; onAddCloud: () => void };

const slot = (tv: boolean, name: string) => (tv ? { "data-slot": name } : {});

function Extra({ extra, mutations, tv }: { extra: CardActions["extra"]; mutations: CardMutations; tv: boolean }) {
  if (extra.kind === "bell") {
    return (
      <Button variant="secondary" icon={extra.icon} aria-pressed={extra.on} onClick={mutations.toggleBell} {...slot(tv, "extra")}>
        {extra.label}
      </Button>
    );
  }
  return (
    <Button variant="secondary" icon="clock-counter-clockwise" onClick={mutations.logTime} {...(tv ? { "data-slot": "extra" } : {})}>
      {t("Log missed play")}
    </Button>
  );
}

/**
 * Play, then Up next, Log missed time (a bell and Set a goal on a wishlist game not out yet) and `···`: Play has its own row on desktop and phone, one row on TV (frame 1a, TV 2b). The status chip is in the
 * header on a desktop and under the cover on a TV.
 */
export function CardActionBar({ header, actions, mutations, onAddCloud }: Props) {
  const upNext = actions.up_next;
  const play = useRef<HTMLButtonElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const { tv } = useDisplay();
  const hasPlay = !!actions.play;
  const live = actions.play?.kind === "pause" || actions.play?.kind === "resume";
  useEffect(() => {
    if (tv) (hasPlay ? play.current : bar.current?.querySelector("button"))?.focus();
  }, [tv, hasPlay]);
  const wishlist = actions.is_wishlist;
  const api = useApi();
  const undoable = useUndoable();
  const [picking, setPicking] = useState(false);
  return (
    <div ref={bar} className="cd-actions">
      {live && (
        <Button ref={play} variant="primary" className="cd-play cd-stop" icon="stop" onClick={mutations.stop} {...(tv ? { "data-pad-start": "", "data-slot": "play" } : {})}>
          {t("Stop and save")}
        </Button>
      )}
      {actions.play && (
        <Button ref={live ? undefined : play} variant={live ? "secondary" : "primary"} className={live ? "cd-pause" : "cd-play"} icon={actions.play.icon} iconFill={!live} onClick={mutations.play} {...(tv ? (live ? { "data-slot": "pause" } : { "data-pad-start": "", "data-slot": "play" }) : {})}>
          {actions.play.label}
        </Button>
      )}
      {tv && actions.finished_before_moth !== null && (
        <label className="cd-before-moth">
          <span>{t("Finished before Moth")}</span>
          <Switch checked={actions.finished_before_moth} label={t("Finished before Moth")} onChange={mutations.setFinishedBeforeMoth} />
        </label>
      )}
      {upNext && (
        <Button variant="secondary" aria-pressed={upNext.on} title={upNext.long_label} onClick={mutations.toggleUpNext} {...slot(tv, "upnext")}>
          <Icon name={upNext.on ? "check" : "list-plus"} />
          {upNext.label}
        </Button>
      )}
      <Extra extra={actions.extra} mutations={mutations} tv={tv} />
      {actions.goal_before && (
        <Button variant="secondary" icon="flag-banner" aria-haspopup="dialog" onClick={() => openWhenLoaded([GoalPicker], () => setPicking(true))} {...slot(tv, "goal")}>
          {actions.goal_before}
        </Button>
      )}
      {picking && (
        <Deferred>
          <GoalPicker item={{ appid: header.appid, name: header.name }} onClose={() => setPicking(false)} onPick={(appids) => void undoable(() => api.setGoalBefore(appids, header.appid))} />
        </Deferred>
      )}
      <MoreMenu appid={header.appid} name={header.name} hidden={actions.hidden || actions.hide_reason !== null} wishlist={wishlist} scope="card" mutations={mutations} onAddCloud={onAddCloud} />
    </div>
  );
}
