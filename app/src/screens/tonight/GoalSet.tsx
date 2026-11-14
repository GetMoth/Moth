import { useCallback, useEffect, useMemo, useState } from "react";
import { useApi } from "../../api";
import { messageOf } from "../../api/errors";
import type { GameCardView } from "../../bindings/GameCardView";
import { Button } from "../../components/Button";
import { coverImage } from "../../components/coverImage";
import { useShell } from "../../shell/context";
import { useUndoable } from "../../shell/useUndoable";
import { GoalSetup, type GoalMutations } from "../card/GoalRow";
import { FinishBy } from "../card/PlanSection";
import { t } from "../../i18n/t";

/** A goal set or changed on Tonight, with the same choices as the game's card. */
export function GoalSet({ appid, onClose }: { appid: string; onClose: () => void }) {
  const api = useApi();
  const { revision } = useShell();
  const undoable = useUndoable();
  const [state, setState] = useState<{ card: GameCardView | null; error: string | null }>({ card: null, error: null });

  useEffect(() => {
    let live = true;
    api.getGameCard(appid).then(
      (card) => live && setState({ card, error: null }),
      (e: unknown) => live && setState({ card: null, error: messageOf(e) }),
    );
    return () => {
      live = false;
    };
  }, [api, appid, revision]);

  const run = useCallback((change: () => Promise<{ undo: string | null; toast?: string }>) => void undoable(change), [undoable]);
  const mutations = useMemo<GoalMutations>(
    () => ({
      setDue: (due) => run(() => api.setGameDue(appid, due)),
      setGoal: (mode, length) => run(() => api.setGameGoal(appid, mode, length)),
      setRelease: (release) => run(() => api.setPlanDueRelease(appid, release)),
      releaseSeen: () => void api.releaseMovedSeen(appid).catch(() => {}),
    }),
    [api, appid, run],
  );

  const { card, error } = state;
  const plan = card?.overview.plan ?? null;
  return (
    <div className="tn-goal-set" role="group" aria-label={card ? t("Goal for {}", card.header.name) : t("Goal")}>
      {card && (
        <div className="tn-goal-set-head">
          <span className="tn-goal-set-cover" aria-hidden="true" style={{ backgroundImage: coverImage(card.header.name, card.header.appid) }} />
          <span className="tn-goal-title">
            <b>{card.header.name}</b>
            {plan && <span data-tone={plan.tone}>{plan.status_label}</span>}
          </span>
          {!plan && (
            <Button variant="ghost" onClick={onClose}>
              {t("Cancel")}
            </Button>
          )}
        </div>
      )}
      {error && (
        <p className="tn-goal-sub" role="alert">
          {error}{" "}
          <Button variant="ghost" onClick={onClose}>
            {t("Close")}
          </Button>
        </p>
      )}
      {card && plan && (
        <div className="gl">
          <GoalSetup plan={plan} mutations={mutations} onDone={onClose}>
            <FinishBy plan={plan} mutations={mutations} />
          </GoalSetup>
        </div>
      )}
      {card && !plan && (
        <div className="tn-goal-set-add">
          <p className="tn-goal-sub">{t("A goal needs the game in Up next, so Moth can plan when you finish it.")}</p>
          <Button variant="secondary" icon="list-plus" onClick={() => run(() => api.queueAdd(appid))}>
            {t("Add to Up next")}
          </Button>
        </div>
      )}
    </div>
  );
}
