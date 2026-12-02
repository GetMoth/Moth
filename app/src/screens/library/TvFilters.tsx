import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { useFocusTrap } from "../../components/useFocusTrap";
import { LAYER_RANK } from "../../pad/promptRegistry";
import { promptsFor } from "../../pad/prompts";
import { usePadAction } from "../../pad/usePadAction";
import { usePrompts } from "../../pad/usePrompts";
import { useLayer } from "../../shell/context";
import { FiltersPanel, type FiltersPanelProps } from "./FiltersPanel";
import { t } from "../../i18n/t";

export type TvFiltersProps = FiltersPanelProps & { onClose: () => void };

/** Y on the Library (frame 1g): the desktop filters as a side panel over the grid. A ticks, X clears, B closes; the grid updates behind it. */
export function TvFilters({ onClose, ...panel }: TvFiltersProps) {
  const ref = useRef<HTMLDivElement>(null);
  useLayer("filters", true, onClose);
  useFocusTrap(ref, onClose);
  usePrompts("filters", promptsFor("filters"), LAYER_RANK);
  usePadAction("pad-x", () => (panel.onClear(), true), { overLayers: true });
  usePadAction("pad-y", () => true, { overLayers: true });

  useEffect(() => {
    const boxes = Array.from(ref.current?.querySelectorAll<HTMLInputElement>('input[type="checkbox"]:checked') ?? []);
    boxes[boxes.length - 1]?.focus();
  }, []);

  return createPortal(
    <>
      <div className="lbtv-scrim" onClick={onClose} />
      <div ref={ref} className="lbtv-panel" role="dialog" aria-modal="true" aria-label={t("Filters")} tabIndex={-1}>
        <FiltersPanel {...panel} />
      </div>
    </>,
    document.body,
  );
}
