import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Icon } from "../components/Icon";
import { useFocusTrap } from "../components/useFocusTrap";
import { useLayer } from "../shell/context";
import { useDisplay } from "../shell/display";
import { useLiveLoad } from "../shell/liveState";
import { LAYER_RANK } from "./promptRegistry";
import { promptsFor } from "./prompts";
import { browserPadSource, type PadSource } from "./padSource";
import { usePad } from "./padContext";
import { usePrompts } from "./usePrompts";
import "../styles/tv-comingback.css";
import { t } from "../i18n/t";

/** Without a pad for this long, the overlay appears. */
export const DISCONNECT_MS = 3000;

export const DISCONNECTED_SENTENCE = "Turn your controller back on, or use the mouse and keyboard.";

/**
 * Frame 1u. Appears 3 seconds after the last pad goes away, only when the pad was what the person was using, Moth has the
 * window focus and nothing is recording. Any pad button dismisses it (`padActions` swallows the press); it comes back only after
 * a new disconnect.
 */
export function DisconnectOverlay({ source = browserPadSource }: { source?: PadSource }) {
  const { tv } = useDisplay();
  const { connected, lastInput } = usePad();
  const load = useLiveLoad();
  const [shown, setShown] = useState(false);
  const everConnected = useRef(false);
  const busy = useRef(false);
  const input = useRef(lastInput);
  const recording = load.kind === "ready" && (!!load.status.live || load.status.open_sessions.length > 0);
  useEffect(() => {
    busy.current = recording;
    input.current = lastInput;
  });

  useEffect(() => {
    if (!tv) return;
    if (connected) {
      everConnected.current = true;
      return;
    }
    if (!everConnected.current || input.current !== "pad") return;
    const timer = setTimeout(() => {
      if (source.read().length === 0 && input.current === "pad" && document.hasFocus() && !busy.current) setShown(true);
    }, DISCONNECT_MS);
    return () => {
      clearTimeout(timer);
      setShown(false);
    };
  }, [tv, connected, source]);

  return tv && shown ? <Lost onClose={() => setShown(false)} /> : null;
}

function Lost({ onClose }: { onClose: () => void }) {
  const root = useRef<HTMLDivElement>(null);
  useLayer("padlost", true, onClose);
  useFocusTrap(root, onClose);
  usePrompts("padlost", promptsFor("padlost"), LAYER_RANK);
  return createPortal(
    <div className="pl-scrim">
      <div ref={root} className="pl-card" role="alertdialog" aria-modal="true" aria-labelledby="pl-title" tabIndex={-1}>
        <Icon name="game-controller" className="pl-icon" />
        <span id="pl-title" className="pl-title">
          {t("Controller disconnected")}
        </span>
        <p className="pl-sentence">{t("Turn your controller back on, or use the mouse and keyboard.")}</p>
        <span className="pl-looking">
          <span className="pl-dot" />
          {t("Looking for a controller")}
        </span>
      </div>
    </div>,
    document.body,
  );
}
