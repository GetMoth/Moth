import { useEffect, useRef } from "react";
import { Icon } from "../components/Icon";
import { useShell } from "./context";
import { stripClearance } from "./stripClearance";
import { t } from "../i18n/t";

/** Navigation C: the Log strip docked above the tabs (Moth Phone.dc.html, ALIGNMENT.md 2.1). Tapping anywhere but Timer opens Quick log; Timer opens it in timer mode. */
export function LogStrip() {
  const shell = useShell();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const scale = Number.parseFloat(ref.current?.closest<HTMLElement>(".m-shell")?.style.getPropertyValue("--ts") ?? "");
    const root = document.documentElement;
    root.style.setProperty("--toast-lift", stripClearance(scale));
    return () => void root.style.removeProperty("--toast-lift");
  }, []);
  return (
    <div ref={ref} className="m-log-strip">
      <button type="button" className="m-log-main" onClick={() => shell.openDialog({ kind: "log" })}>
        <Icon name="plus-circle" size={20} />
        <span>{t("Log play")}</span>
      </button>
      <button type="button" className="m-log-timer" onClick={() => shell.openDialog({ kind: "log", timer: true })}>
        <Icon name="timer" size={18} />
        <span>{t("Timer")}</span>
      </button>
    </div>
  );
}
