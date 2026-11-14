import type { ChoiceFacet } from "../../bindings/ChoiceFacet";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/Dialog";
import { useLayer } from "../../shell/context";
import { t } from "../../i18n/t";

export type TvShelfPickerProps = { shelves: ReadonlyArray<ChoiceFacet>; onPick: (name: string) => void; onClose: () => void };

/** "Add to shelf" with a pad: the shelves as a short list of buttons instead of a select. */
export function TvShelfPicker({ shelves, onPick, onClose }: TvShelfPickerProps) {
  useLayer("shelfpick", true, onClose);
  return (
    <Dialog title={t("Add to shelf")} onClose={onClose} className="lbtv-shelfpick">
      <div className="lbtv-shelfpick-list">
        {shelves.length === 0 && <p>{t("You have no shelves yet. Make one from Filters.")}</p>}
        {shelves.map((s) => (
          <Button key={s.value} variant="secondary" onClick={() => onPick(s.value)}>
            {s.label}
          </Button>
        ))}
      </div>
    </Dialog>
  );
}
