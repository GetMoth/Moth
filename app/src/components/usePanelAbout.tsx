import { useId, useState } from "react";
import { Button } from "./Button";
import type { PanelFrame } from "./panelContext";
import { t } from "../i18n/t";

/** The explanation of a panel: behind an "i" on desktop, shown whenever the panel is open, always shown outside a grid (the phone). Render the button in the panel head and the text below the content. */
export function usePanelAbout(panel: PanelFrame | null, title: string, text?: string | null) {
  const [asked, setAsked] = useState(false);
  const id = useId();
  if (!text) return { button: null, about: null };
  const shown = !panel || panel.more || asked;
  return {
    button:
      panel && !panel.more ? (
        <Button variant="ghost" iconOnly icon="info" className="pn-info" aria-expanded={asked} aria-controls={asked ? id : undefined} aria-label={t("About {}", title)} title={t("About {}", title)} onClick={() => setAsked(!asked)} />
      ) : null,
    about: shown ? (
      <p id={id} className="pn-about yr-foot">
        {text}
      </p>
    ) : null,
  };
}
