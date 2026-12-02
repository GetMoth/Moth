import { useId, useState, type FocusEvent, type ReactNode } from "react";
import type { KeyFigure as Figure } from "../../bindings/KeyFigure";
import { Button } from "../../components/Button";
import { usePanel, type PanelSize } from "../../components/panelContext";
import { PanelGrip, PanelTitle } from "../../components/PanelParts";
import { usePanelAbout } from "../../components/usePanelAbout";
import { KeyFigure } from "../../components/KeyFigure";
import { focusedOf, leftChart, type Focused } from "./chartFocus";
import { t } from "../../i18n/t";

export type ChartCardProps = { title: string; figure: Figure; note: string; colour?: string; foot?: string; id?: string; size?: PanelSize; children: ReactNode };

/** A year panel: grip and title (click to open to full width), an "i" for its explanation and a collapse toggle, then the key figure and note; open by default. On the phone it is a plain section (no grip, no expand). */
export function ChartCard({ title, figure, note, colour, foot, id, size = "m", children }: ChartCardProps) {
  const [open, setOpen] = useState(true);
  const body = useId();
  const [focused, setFocused] = useState<Focused | null>(null);
  const panel = usePanel(id ?? title, size);
  const { button: info, about } = usePanelAbout(panel, title, foot);
  const left = (e: FocusEvent<HTMLElement>) => {
    if (leftChart(e)) setFocused(null);
  };
  return (
    <section className="yr-chart pn" data-collapsed={open || panel?.open ? undefined : "true"} aria-label={title} onFocus={(e) => setFocused(focusedOf(e))} onBlur={left} {...panel?.props}>
      <div className="pn-head">
        <PanelGrip panel={panel} title={title} />
        <PanelTitle panel={panel} title={title} level={3} />
        {info}
        {!panel?.open && <Button variant="ghost" iconOnly icon={open ? "caret-up" : "caret-down"} aria-expanded={open} aria-controls={body} aria-label={open ? t("Hide {}", title) : t("Show {}", title)} title={open ? t("Hide {}", title) : t("Show {}", title)} onClick={() => setOpen(!open)} />}
      </div>
      <div className="yr-chart-head">
        <KeyFigure value={figure.value} label={figure.label} color={colour} focused={focused} />
        <p className="yr-chart-note">{note}</p>
      </div>
      <div id={body} hidden={!open && !panel?.open} className="yr-chart-body">
        {children}
        {focused && (
          <p className="yr-readout" aria-hidden="true">
            <b className="yr-mono">{focused.value}</b> {focused.label}
          </p>
        )}
        {about}
      </div>
    </section>
  );
}
