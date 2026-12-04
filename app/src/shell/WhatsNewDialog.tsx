import { useCallback, useEffect, useRef } from "react";
import type { ReleaseNotes } from "../bindings/ReleaseNotes";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { t } from "../i18n/t";
import { usePadAction } from "../pad/usePadAction";
import { DIALOG_SELECTOR } from "./spatialNav";

type Props = {
  notes: ReleaseNotes;
  onClose: () => void;
  /** Present before an install: the button that goes ahead. Absent after an update: just Close. */
  confirm?: string;
  onConfirm?: () => void;
};

const STEP = 0.6;

const overflows = (body: Element) => body.scrollHeight > body.clientHeight + 1;
const atBottom = (body: Element) => body.scrollTop + body.clientHeight >= body.scrollHeight - 1;

/** Scrolls the notes a step while they are the top dialog and not yet at that end; false leaves the key to focus movement. */
function step(body: HTMLElement | null, dir: 1 | -1): boolean {
  if (!body || !overflows(body)) return false;
  const dialogs = document.querySelectorAll(DIALOG_SELECTOR);
  if (dialogs[dialogs.length - 1] !== body.closest(DIALOG_SELECTOR)) return false;
  if (dir > 0 ? atBottom(body) : body.scrollTop <= 0) return false;
  const smooth = !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  body.scrollBy({ top: dir * body.clientHeight * STEP, behavior: smooth ? "smooth" : "auto" });
  return true;
}

/** The release notes for one version: shown before Update, and once after an update. */
export function WhatsNewDialog({ notes, onClose, confirm, onConfirm }: Props) {
  const top = useRef<HTMLParagraphElement>(null);
  const body = useCallback(() => top.current?.closest<HTMLElement>(".dialog-body") ?? null, []);

  useEffect(() => {
    const el = body();
    if (!el) return;
    const check = () => el.toggleAttribute("data-more", overflows(el) && !atBottom(el));
    check();
    el.addEventListener("scroll", check, { passive: true });
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(check);
    ro?.observe(el);
    for (const child of Array.from(el.children)) ro?.observe(child);
    return () => {
      el.removeEventListener("scroll", check);
      ro?.disconnect();
    };
  }, [body]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      if (step(body(), e.key === "ArrowDown" ? 1 : -1)) e.preventDefault();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [body]);
  usePadAction("pad-down", () => step(body(), 1), { overLayers: true, first: true });
  usePadAction("pad-up", () => step(body(), -1), { overLayers: true, first: true });

  const sections = notes.sections ?? [];
  return (
    <Dialog
      className="wn-dialog"
      title={t("What's new in {}", notes.version)}
      kicker={notes.date}
      onClose={onClose}
      actions={
        <>
          <Button variant="ghost" onClick={onClose}>
            {confirm ? t("Not now") : t("Close")}
          </Button>
          {confirm && onConfirm && <Button onClick={onConfirm}>{confirm}</Button>}
        </>
      }
    >
      <p ref={top} className="wn-summary" data-row="notes-summary" lang="en" dir="ltr">
        {notes.summary}
      </p>
      {sections.length > 0 ? (
        <div className="wn-sections">
          {sections.map((sec, i) => (
            <section key={`${i}:${sec.title}`} className="wn-sec">
              <h3 className="wn-sec-h" lang="en" dir="ltr">
                {sec.title}
              </h3>
              <ul className="wn-list" data-row="notes-changes" lang="en" dir="ltr">
                {sec.changes.map((c, j) => (
                  <li key={`${j}:${c}`}>{c}</li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      ) : (
        <ul className="wn-list" data-row="notes-changes" lang="en" dir="ltr">
          {notes.changes.map((c, j) => (
            <li key={`${j}:${c}`}>{c}</li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}
