import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { useLayer } from "../../shell/context";
import { t } from "../../i18n/t";

export type TvQueueMenuProps = {
  name: string;
  index: number;
  count: number;
  onEarlier: () => void;
  onLater: () => void;
  onRemove: () => void;
  onCarry: () => void;
  onClose: () => void;
};

/** X on a queued cover (frame 1b): what the hover controls did, as a short list a pad can choose from. */
export function TvQueueMenu({ name, index, count, onEarlier, onLater, onRemove, onCarry, onClose }: TvQueueMenuProps) {
  useLayer("qmenu", true, onClose);
  const choose = (run: () => void) => () => {
    onClose();
    run();
  };
  return (
    <Dialog title={name} kicker={t("Up next · {} of {}", index + 1, count)} onClose={onClose} className="tn-qmenu">
      <div className="tn-qmenu-list">
        <Button variant="secondary" icon="arrow-left" disabled={index === 0} onClick={choose(onEarlier)}>
          {t("Move earlier")}
        </Button>
        <Button variant="secondary" icon="arrow-right" disabled={index >= count - 1} onClick={choose(onLater)}>
          {t("Move later")}
        </Button>
        <Button variant="secondary" icon="arrows-left-right" disabled={count < 2} onClick={choose(onCarry)}>
          {t("Move with the D-pad")}
        </Button>
        <Button variant="ghost" icon="x" onClick={choose(onRemove)}>
          {t("Remove from Up next")}
        </Button>
      </div>
    </Dialog>
  );
}
