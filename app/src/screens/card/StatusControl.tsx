import { useState } from "react";
import type { CardActions } from "../../bindings/CardActions";
import type { FillHoursPrompt } from "../../bindings/FillHoursPrompt";
import type { Status } from "../../bindings/Status";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { Switch } from "../../components/Switch";
import { FinishedWhenDialog } from "../../dialogs/FinishedWhenDialog";
import { useDisplay } from "../../shell/display";
import { FillHoursAsk } from "../../shell/FillHoursAsk";
import { StatusDot } from "./CardHeader";
import { PopMenu, type PopItem } from "./PopMenu";
import { statusRows, statusChoices } from "./statusRows";
import type { CardMutations } from "./useCardMutations";
import { t } from "../../i18n/t";

type Props = { name: string; status: Status; statusLabel: string; live: boolean; actions: CardActions; mutations: CardMutations };

function useStatusFlow(name: string, mutations: CardMutations) {
  const [asking, setAsking] = useState(false);
  const [fill, setFill] = useState<FillHoursPrompt[]>([]);
  const finish = (beforeMoth: boolean) => {
    setAsking(false);
    void mutations
      .setStatus("finished", beforeMoth)
      .then((applied) => (applied ? mutations.askFillHours() : null))
      .then((p) => setFill(p ? [p] : []));
  };
  const dialogs = (
    <>
      {fill.length > 0 && <FillHoursAsk prompts={fill} onSettled={(appids) => setFill((all) => all.filter((p) => !appids.includes(p.appid)))} onLater={() => setFill([])} />}
      {asking && <FinishedWhenDialog subject={name} onClose={() => setAsking(false)} onChoose={finish} />}
    </>
  );
  return { pick: (s: Status) => (s === "finished" ? setAsking(true) : void mutations.setStatus(s)), dialogs };
}

/**
 * The card's one status control: a chip (dot, label, caret) that opens the five states with a line on what each does; Finished asks
 * "When did you finish?" first, and "Finished before Moth" sits at the foot of the menu. On a pad the same rows are a short list.
 */
export function StatusControl({ name, status, statusLabel, live, actions, mutations }: Props) {
  const { tv } = useDisplay();
  const { pick, dialogs } = useStatusFlow(name, mutations);
  const dot = <StatusDot status={status} live={live && status === "playing"} />;
  if (actions.status_options.length === 0) {
    return (
      <span className="cd-chip-status" data-static="">
        {dot}
        {statusLabel}
      </span>
    );
  }
  const items: PopItem[] = statusChoices(actions.status_options, status).map((o) => {
    const row = statusRows()[o.status];
    return { id: o.status, label: o.label, icon: row?.icon, iconFill: row?.fill, tone: row?.tone, hint: row?.hint, selected: o.status === status, disabled: !o.enabled, run: () => o.status !== status && pick(o.status) };
  });
  const foot =
    !tv && actions.finished_before_moth !== null ? (
      <label className="cd-before-moth">
        <span>{t("Finished before Moth")}</span>
        <Switch checked={actions.finished_before_moth} label={t("Finished before Moth")} onChange={mutations.setFinishedBeforeMoth} />
      </label>
    ) : null;
  return (
    <>
      <PopMenu
        label={t("Status")}
        items={items}
        footer={foot}
        width={300}
        trigger={(p) =>
          tv ? (
            <Button variant="secondary" data-slot="status" {...p}>
              {dot}
              {statusLabel}
              <Icon name="caret-down" />
            </Button>
          ) : (
            <button type="button" className="cd-chip-status" {...p}>
              {dot}
              {statusLabel}
              <Icon name="caret-down" />
            </button>
          )
        }
      />
      {dialogs}
    </>
  );
}
