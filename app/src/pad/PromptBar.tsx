import { useCallback, useRef, useSyncExternalStore } from "react";
import { useShell } from "../shell/context";
import { useDisplay } from "../shell/display";
import { PadGlyph } from "./glyphs";
import { usePad } from "./padContext";
import { promptList } from "./promptRegistry";
import { t } from "../i18n/t";

function useBarHeight() {
  const observer = useRef<ResizeObserver | null>(null);
  return useCallback((el: HTMLElement | null) => {
    const root = document.documentElement;
    observer.current?.disconnect();
    observer.current = null;
    if (!el) {
      root.style.removeProperty("--tv-bar-h");
      return;
    }
    const set = () => root.style.setProperty("--tv-bar-h", `${el.offsetHeight - parseFloat(getComputedStyle(el).paddingBottom || "0")}px`);
    const settle = () => {
      set();
      const focused = document.activeElement;
      if (focused instanceof HTMLElement && focused.getBoundingClientRect().bottom > el.getBoundingClientRect().top) focused.scrollIntoView({ block: "nearest" });
    };
    set();
    if (typeof ResizeObserver === "undefined") return;
    observer.current = new ResizeObserver(() => requestAnimationFrame(settle));
    observer.current.observe(el);
  }, []);
}

/** Shown only in TV mode while the controller was the last thing used; the mouse or keyboard hides it until the next pad press. */
export function PromptBar() {
  const { tv } = useDisplay();
  const { glyphs, lastInput, active } = usePad();
  const { prompts: registry, topLayer } = useShell();
  const barRef = useBarHeight();
  const entry = useSyncExternalStore(registry.subscribe, registry.snapshot);
  if (!tv || !active || lastInput !== "pad") return null;

  const list = promptList(entry, topLayer);
  if (list.length === 0) return null;
  return (
    <nav ref={barRef} className="pad-bar" aria-label={t("Controller buttons")} data-set={glyphs}>
      <ul className="pad-bar-list">
        {list.map((q, i) => (
          <li key={`${q.button}-${i}`} className="pad-bar-item">
            <PadGlyph button={q.button} set={glyphs} />
            <span>{q.label}</span>
          </li>
        ))}
      </ul>
    </nav>
  );
}
