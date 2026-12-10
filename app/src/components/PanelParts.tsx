import { usePhone } from "../shell/usePhonePlatform";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { coverImage } from "./coverImage";
import type { PanelFrame } from "./panelContext";
import { t } from "../i18n/t";

export function PanelGrip({ panel, title }: { panel: PanelFrame | null; title: string }) {
  if (!panel) return null;
  return (
    <button
      type="button"
      className="pn-grip"
      aria-label={panel.sizable ? t("Move {}: drag or use arrow keys. Shift and an arrow key resizes.", title) : t("Move {}: drag or use arrow keys.", title)}
      title={panel.sizable ? t("Drag to move. Drag the panel's right or bottom edge to resize.") : t("Drag to move.")}
      {...panel.handle}
    >
      <i className="ph ph-dots-six-vertical" aria-hidden="true" />
    </button>
  );
}

export function PanelTitle({ panel, title, level = 2, id }: { panel: PanelFrame | null; title: string; level?: 2 | 3; id?: string }) {
  const Tag = level === 2 ? "h2" : "h3";
  const phone = usePhone();
  return (
    <Tag id={id} className="pn-title">
      {panel && !phone ? (
        <button type="button" aria-expanded={panel.open} onClick={panel.toggle}>
          {title}
        </button>
      ) : (
        title
      )}
    </Tag>
  );
}

export function PanelHead({ panel, title, level, children }: { panel: PanelFrame | null; title: string; level?: 2 | 3; children?: ReactNode }) {
  return (
    <div className="pn-head">
      <PanelGrip panel={panel} title={title} />
      <PanelTitle panel={panel} title={title} level={level} />
      {children}
    </div>
  );
}

function hiddenRows(list: HTMLElement) {
  const box = list.getBoundingClientRect();
  return [...list.children].filter((el) => {
    if (el.matches(".yr-span-axisrow, .yr-wait-axis, .yp-list-title")) return false;
    const at = el.getBoundingClientRect();
    if (getComputedStyle(el).display === "none") return true;
    return box.width > 0 && box.height > 0 && (at.left >= box.right - 1 || at.top >= box.bottom - 1);
  }).length;
}

function showAllRows(list: HTMLElement) {
  list.dataset.all = "true";
  return hiddenRows(list);
}

function cutRowsAgain(list: HTMLElement) {
  delete list.dataset.all;
  return hiddenRows(list);
}

/** Follows a list that a short panel cuts: says how many rows did not fit and opens the panel to show them, or shows them in place when no panel is around it. The list is the element just before it. */
export function PanelCut() {
  const at = useRef<HTMLSpanElement>(null);
  const [cut, setCut] = useState(0);
  useEffect(() => {
    const list = at.current?.previousElementSibling;
    if (!(list instanceof HTMLElement)) return;
    const measure = () => setCut(hiddenRows(list));
    measure();
    const changed = new MutationObserver(() => setCut(cutRowsAgain(list)));
    changed.observe(list, { childList: true });
    if (typeof ResizeObserver === "undefined") return () => changed.disconnect();
    const watch = new ResizeObserver(measure);
    watch.observe(list);
    return () => {
      changed.disconnect();
      watch.disconnect();
    };
  }, []);
  const open = () => {
    const title = at.current?.closest("[data-panel]")?.querySelector<HTMLElement>(".pn-title button");
    if (title) return title.click();
    const list = at.current?.previousElementSibling;
    if (list instanceof HTMLElement) setCut(showAllRows(list));
  };
  return (
    <span ref={at} className="pn-cut-at">
      {cut > 0 && (
        <button type="button" className="pn-cut" onClick={open}>
          {t("+{} more", cut)}
        </button>
      )}
    </span>
  );
}

export function PanelBar({ children, actions }: { children?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="pn-bar">
      <div className="pn-bar-text">{children}</div>
      {actions && <div className="pn-bar-acts">{actions}</div>}
    </div>
  );
}

export type PanelRow = { key: string; name: string; value: string; appid?: string; fraction?: number | null; onOpen?: () => void };

export function PanelList({ title, rows, max }: { title?: string; rows: ReadonlyArray<PanelRow>; max?: number }) {
  const shown = max === undefined ? rows : rows.slice(0, max);
  if (shown.length === 0) return null;
  return (
    <div className="pn-list">
      {title && <div className="pn-list-title">{title}</div>}
      {shown.map((r, i) => {
        const inner = (
          <>
            {r.appid !== undefined && <span className="pn-list-cover" aria-hidden="true" style={{ backgroundImage: coverImage(r.name, r.appid) }} />}
            <span className="pn-list-name" title={r.name}>
              {r.name}
            </span>
            <span className="pn-list-gap" />
            {r.fraction != null && (
              <span className="pn-list-bar" aria-hidden="true">
                <span data-first={i === 0 || undefined} style={{ width: `${Math.max(4, Math.min(100, r.fraction * 100)).toFixed(1)}%` }} />
              </span>
            )}
            <span className="pn-list-val">{r.value}</span>
          </>
        );
        return r.onOpen ? (
          <button key={r.key} type="button" className="pn-list-row" aria-label={t("Open {} {}", r.name, r.value)} onClick={r.onOpen}>
            {inner}
          </button>
        ) : (
          <div key={r.key} className="pn-list-row">
            {inner}
          </div>
        );
      })}
    </div>
  );
}
