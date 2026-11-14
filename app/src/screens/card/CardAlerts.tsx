import type { CardAlert } from "../../bindings/CardAlert";
import type { HideReason } from "../../bindings/HideReason";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import type { CardMutations } from "./useCardMutations";
import { t } from "../../i18n/t";

const hiddenLine = (reason: HideReason): string => (reason === "not_a_game" ? t("Hidden from your Library and left out of your statistics, as not a game.") : t("Hidden from your Library. Your statistics still count it."));

function StoreHours({ alert, mutations }: { alert: Extract<CardAlert, { kind: "store_hours" }>; mutations: CardMutations }) {
  return (
    <div className="cd-alert">
      <Icon name="warning-diamond" />
      <span className="cd-alert-text">{alert.text}</span>
      <div className="cd-alert-btns">
        <Button variant="ghost" onClick={() => mutations.ignoreStore(alert)}>
          {alert.ignore_label}
        </Button>
        {alert.fix_label && (
          <Button variant="secondary" onClick={() => mutations.fixStore(alert)}>
            {alert.fix_label}
          </Button>
        )}
      </div>
    </div>
  );
}

/** The strip above the tabs, only when something applies: a store disagreeing about hours, a subscription leaving, or the game being hidden. */
export function CardAlerts({ alerts, hideReason, mutations }: { alerts: ReadonlyArray<CardAlert>; hideReason: HideReason | null; mutations: CardMutations }) {
  return (
    <>
      {hideReason && (
        <div className="cd-alert">
          <Icon name="eye-slash" />
          <span className="cd-alert-text">{hiddenLine(hideReason)}</span>
          <div className="cd-alert-btns">
            <Button variant="secondary" onClick={mutations.showAgain}>
              {t("Show again")}
            </Button>
          </div>
        </div>
      )}
      {alerts.map((a) =>
        a.kind === "store_hours" ? (
          <StoreHours key={`s-${a.store}`} alert={a} mutations={mutations} />
        ) : (
          <div key="sub" className="cd-alert" data-urgent={a.urgent}>
            <Icon name="clock-countdown" />
            <span className="cd-alert-text">{a.text}</span>
          </div>
        ),
      )}
    </>
  );
}
