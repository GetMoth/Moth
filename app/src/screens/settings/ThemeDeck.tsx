import { useEffect, useId, useRef, useState } from "react";
import type { OptionRow } from "../../bindings/OptionRow";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { t } from "../../i18n/t";
import { ThemePreview } from "./ThemePreview";
import { hasPreview } from "./previewFiles";

type Pick = (key: string, value: string) => void;
type Option = OptionRow["options"][number];

const shut = (o: Option) => o.licence?.state === "locked" || o.licence?.state === "expired";

/** Settings' themes as one scrolling line of collection cards: each theme's game card with its effect. */
export function ThemeDeck({ row, onPick }: { row: OptionRow; onPick: Pick }) {
  const name = useId();
  const deck = useRef<HTMLDivElement>(null);
  const [hot, setHot] = useState<string | null>(null);
  const [ends, setEnds] = useState({ start: true, end: true });
  const cool = (value: string) => setHot((h) => (h === value ? null : h));
  const shown = row.options.find((o) => o.value === hot) ?? row.options.find((o) => o.on);

  const edges = () => {
    const el = deck.current;
    if (el) setEnds({ start: el.scrollLeft < 4, end: el.scrollLeft + el.clientWidth > el.scrollWidth - 4 });
  };

  useEffect(() => {
    const el = deck.current;
    if (!el) return undefined;
    const on = el.querySelector<HTMLElement>(".th-cc:has(input:checked)");
    if (on) el.scrollLeft = Math.max(0, on.offsetLeft - el.clientWidth / 2 + on.offsetWidth / 2);
    edges();
    const wheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
      const room = e.deltaY > 0 ? el.scrollWidth - el.clientWidth - el.scrollLeft : el.scrollLeft;
      if (room < 2) return;
      e.preventDefault();
      el.scrollLeft += e.deltaY;
    };
    const resize = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(edges);
    resize?.observe(el);
    el.addEventListener("wheel", wheel, { passive: false });
    return () => {
      el.removeEventListener("wheel", wheel);
      resize?.disconnect();
    };
  }, []);

  const move = (dir: number) => {
    const el = deck.current;
    if (!el) return;
    const sign = getComputedStyle(el).direction === "rtl" ? -1 : 1;
    el.scrollBy({ left: sign * dir * el.clientWidth * 0.8, behavior: "smooth" });
  };

  return (
    <div className="th-deck-wrap">
      <div className="th-deck-row" data-start={ends.start ? "" : undefined} data-end={ends.end ? "" : undefined}>
        <Button variant="secondary" iconOnly icon="caret-left" aria-label={t("Back")} className="th-deck-nav" data-side="start" tabIndex={-1} onClick={() => move(-1)} />
        <div ref={deck} role="radiogroup" aria-label={row.label} className="th-deck" onScroll={edges}>
          {row.options.map((o) => {
            const locked = shut(o);
            return (
              <label key={o.value} className="th-cc" data-card={o.value} data-licence={o.licence?.state} onPointerEnter={() => setHot(o.value)} onPointerLeave={() => cool(o.value)} onFocus={() => setHot(o.value)} onBlur={() => cool(o.value)}>
                <input type="radio" name={name} value={o.value} checked={o.on} disabled={locked} onChange={() => !locked && onPick(row.key, o.value)} />
                <span className="th-cc-art">
                  {hasPreview(o.value) ? <ThemePreview theme={o.value} playing={o.on || hot === o.value} locked={locked} /> : <span className="st-card-prev" aria-hidden="true" />}
                </span>
                <span className="th-cc-name">
                  {o.on && <Icon name="check" size={14} />}
                  {o.label}
                </span>
              </label>
            );
          })}
        </div>
        <Button variant="secondary" iconOnly icon="caret-right" aria-label={t("Next")} className="th-deck-nav" data-side="end" tabIndex={-1} onClick={() => move(1)} />
      </div>
      {shown && (
        <p className="th-deck-now" aria-live="polite">
          <b>{shown.label}</b>
          {shown.hint && <span className="th-deck-hint">{shown.hint}</span>}
          {shown.status && <span className="st-card-status">{shown.status}</span>}
        </p>
      )}
    </div>
  );
}
