import { useEffect, useRef, type KeyboardEvent } from "react";
import type { ChoiceProps } from "./choice";
import { Icon } from "./Icon";
import { isRtl } from "../screens/rewind/player";

/** `badge` is a small count after the label; `ariaLabel` is the tab's full spoken name when the count needs words. */
export type TabItem<T extends string> = { id: T; label: string; icon?: string; badge?: number; ariaLabel?: string };

export type TabsProps<T extends string> = ChoiceProps<T> & {
  items: ReadonlyArray<TabItem<T>>;
  variant?: "nav" | "sheet";
  /** The D-pad passes over it (TV mode: LT and RT change the tab). */
  padSkip?: boolean;
};

const TAB_KEYS: Record<string, (i: number, n: number) => number> = {
  ArrowRight: (i) => i + 1,
  ArrowLeft: (i) => i - 1,
  Home: () => 0,
  End: (_i, n) => n - 1,
};

const wrap = (i: number, n: number) => (i + n) % n;

export function Tabs<T extends string>({ items, value, onChange, label, variant = "nav", padSkip }: TabsProps<T>) {
  const bar = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = bar.current;
    if (!el) return;
    const edges = () => {
      const scrolled = Math.abs(el.scrollLeft);
      el.toggleAttribute("data-more-start", scrolled > 1);
      el.toggleAttribute("data-more-end", scrolled + el.clientWidth < el.scrollWidth - 1);
    };
    edges();
    el.addEventListener("scroll", edges, { passive: true });
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(edges);
    ro?.observe(el);
    return () => {
      el.removeEventListener("scroll", edges);
      ro?.disconnect();
    };
  }, [variant]);

  useEffect(() => {
    const el = bar.current;
    const tab = el?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]');
    if (!el || !tab) return;
    const [view, box] = [el.getBoundingClientRect(), tab.getBoundingClientRect()];
    if (box.left < view.left) el.scrollLeft += box.left - view.left;
    else if (box.right > view.right) el.scrollLeft += box.right - view.right;
  }, [value]);

  if (variant === "nav") {
    return (
      <nav aria-label={label} className="m-tabs-nav" data-pad-skip={padSkip ? "" : undefined}>
        {items.map((t) => (
          <button key={t.id} type="button" aria-current={t.id === value ? "page" : undefined} onClick={() => onChange(t.id)}>
            {t.icon && <Icon name={t.icon} />}
            <span>{t.label}</span>
          </button>
        ))}
      </nav>
    );
  }

  const move = (e: KeyboardEvent<HTMLDivElement>) => {
    const flipped = isRtl() ? (e.key === "ArrowRight" ? "ArrowLeft" : e.key === "ArrowLeft" ? "ArrowRight" : e.key) : e.key;
    const step = TAB_KEYS[flipped];
    if (!step) return;
    e.preventDefault();
    const at = wrap(step(items.findIndex((t) => t.id === value), items.length), items.length);
    const target = items[at];
    if (!target) return;
    onChange(target.id);
    bar.current?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[at]?.focus();
  };

  return (
    <div ref={bar} role="tablist" aria-label={label} className="m-tabs-sheet" onKeyDown={move}>
      {items.map((t) => (
        <button key={t.id} type="button" role="tab" aria-selected={t.id === value} tabIndex={t.id === value ? 0 : -1} aria-label={t.ariaLabel} onClick={() => onChange(t.id)}>
          {t.label}
          {t.badge ? (
            <span className="st-badge" aria-hidden="true">
              {t.badge}
            </span>
          ) : null}
        </button>
      ))}
    </div>
  );
}
