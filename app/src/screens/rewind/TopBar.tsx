import type { ReactNode } from "react";
import type { RewindChapter } from "../../bindings/RewindChapter";
import { LogoMark } from "../../shell/LogoMark";
import { progressLabel } from "./player";

export type TopBarProps = { title: string; chapters: readonly RewindChapter[]; current: number; epoch: number; stopped: boolean; bindFill: (el: HTMLElement | null) => void; onGo: (i: number) => void; children: ReactNode };

/** The brand, N segments (one per chapter that plays) with "Chapter name · NN / total" beneath, and the controls. */
export function TopBar({ title, chapters, current, epoch, stopped, bindFill, onGo, children }: TopBarProps) {
  const now = chapters[current];
  return (
    <div className="rw-top">
      <span className="rw-brand">
        <LogoMark size={26} />
        <span>{title}</span>
      </span>
      <div className="rw-progress">
        <div className="rw-segs" role="group" aria-label={title}>
          {chapters.map((c, i) => (
            <button key={c.id} type="button" className="rw-seg" data-state={i < current ? "past" : i === current ? "current" : "next"} aria-label={c.label} title={c.label} aria-current={i === current ? "step" : undefined} onClick={() => onGo(i)}>
              {i === current && <span key={epoch} ref={bindFill} className="rw-seg-fill" data-stopped={stopped || undefined} />}
            </button>
          ))}
        </div>
        {now && (
          <span className="rw-seg-label" aria-live="polite">
            {progressLabel(now.label, now.index, chapters.length)}
          </span>
        )}
      </div>
      {children}
    </div>
  );
}
