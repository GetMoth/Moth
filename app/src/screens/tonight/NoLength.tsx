import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { t } from "../../i18n/t";
import { useOverlays } from "../../shell/overlayContext";

/** Plan's line for queued games with no length (`PlanView.no_length`), with the two ways to give them one. Desktop and phone Queue, and the TV Plan panel. */
export function NoLengthStrip({ text }: { text: string }) {
  const { openTypeLengths, openIgdbKey } = useOverlays();
  return (
    <div className="tn-nolen" role="status" data-testid="no-length">
      <Icon name="hourglass-medium" />
      <span className="tn-nolen-text">{text}</span>
      <span className="tn-nolen-actions">
        <Button size="sm" variant="secondary" onClick={openTypeLengths}>
          {t("Type lengths")}
        </Button>
        <Button size="sm" variant="ghost" onClick={openIgdbKey}>
          {t("Add an IGDB key")}
        </Button>
      </span>
    </div>
  );
}
