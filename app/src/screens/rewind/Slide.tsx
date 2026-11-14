import { useLayoutEffect, useRef, type RefObject } from "react";
import { t } from "../../i18n/t";
import type { RewindChapter } from "../../bindings/RewindChapter";
import type { RewindView } from "../../bindings/RewindView";
import { rewindBackground } from "../../fx";
import { useDisplay } from "../../shell/display";
import { ChapterContent } from "./ChapterContent";
import { fitChapter } from "./fit";

/** On a TV a chapter that is taller than the safe area is shrunk to fit it (see fit.ts). */
function useTvFit(ref: RefObject<HTMLElement | null>, on: boolean) {
  useLayoutEffect(() => {
    const host = ref.current;
    if (!on || !host) return;
    const run = () => {
      const root = host.firstElementChild as HTMLElement | null;
      if (root?.classList.contains("rwa")) fitChapter(root, host.clientHeight);
    };
    run();
    window.addEventListener("resize", run);
    void document.fonts?.ready.then(run);
    return () => window.removeEventListener("resize", run);
  }, [ref, on]);
}

/** Off the TV the chapter's scrolling body is a named region the keyboard can focus and scroll. */
function useScrollRegion(ref: RefObject<HTMLElement | null>, on: boolean, label: string) {
  useLayoutEffect(() => {
    const host = ref.current;
    const root = host?.firstElementChild;
    if (!on || !root?.classList.contains("rwa")) return;
    root.setAttribute("tabindex", "0");
    root.setAttribute("role", "region");
    root.setAttribute("aria-label", t("{}, scrolls", label));
  }, [ref, on, label]);
}

/** The one chapter on screen: its own glow over the dark ground, mounted when it opens and gone when it closes. */
export function Slide({ view, chapter }: { view: RewindView; chapter: RewindChapter }) {
  const ref = useRef<HTMLElement>(null);
  const { tv } = useDisplay();
  useTvFit(ref, tv);
  useScrollRegion(ref, !tv, chapter.label);
  return (
    <section ref={ref} className="rw-slide" data-rw={chapter.id} aria-label={chapter.label} style={{ background: rewindBackground(chapter.background) }}>
      <ChapterContent view={view} chapter={chapter} />
    </section>
  );
}
