import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { useLayer } from "../shell/context";
import { LAYER_RANK } from "./promptRegistry";
import { promptsFor } from "./prompts";
import { NumberStepper } from "./NumberStepper";
import { usePadAction } from "./usePadAction";
import { usePrompts } from "./usePrompts";
import { t } from "../i18n/t";

export type StepDialogProps = {
  title: string;
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  format?: (value: number) => string;
  onChange: (next: number) => void;
  onClose: () => void;
};

/** One number on a pad (the fill-hours grid's hours box): minus, the value and plus in a small dialog; Menu or Done closes it. */
export function StepDialog({ title, label, value, min, max, step, format, onChange, onClose }: StepDialogProps) {
  useLayer("choice", true, onClose);
  usePrompts("log", promptsFor("step"), LAYER_RANK + 1);
  usePadAction("pad-menu", () => (onClose(), true), { overLayers: true });
  return (
    <Dialog title={title} onClose={onClose} className="pad-step-dialog" actions={<Button variant="primary" onClick={onClose}>{t("Done")}</Button>}>
      <NumberStepper value={value} onChange={onChange} min={min} max={max} step={step} label={label} format={format} />
    </Dialog>
  );
}
