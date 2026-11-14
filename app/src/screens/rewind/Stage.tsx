import { useCallback, useEffect, useRef, type MouseEvent, type PointerEvent, type ReactNode } from "react";
import { HOLD_MS, isRightHalf, isRtl } from "./player";

const INTERACTIVE = 'button, a, input, select, textarea, label, summary, [role="switch"], [role="button"], [data-rw-keep]';

export type StageProps = { onPrev: () => void; onNext: () => void; onHold: (on: boolean) => void; children: ReactNode };

/** Story-style tap zones: the right half goes on, the left half back, and a press held past 250 ms pauses while it lasts. */
export function Stage({ onPrev, onNext, onHold, children }: StageProps) {
  const timer = useRef<number | undefined>(undefined);
  const held = useRef(false);

  const release = useCallback(() => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    if (held.current) onHold(false);
  }, [onHold]);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  const press = (e: PointerEvent<HTMLDivElement>) => {
    if ((e.target as Element).closest(INTERACTIVE)) return;
    held.current = false;
    timer.current = window.setTimeout(() => {
      held.current = true;
      onHold(true);
    }, HOLD_MS);
  };

  const lift = () => {
    release();
  };

  const tap = (e: MouseEvent<HTMLDivElement>) => {
    if ((e.target as Element).closest(INTERACTIVE)) return;
    if (held.current) {
      held.current = false;
      return;
    }
    const box = e.currentTarget.getBoundingClientRect();
    const width = box.width || window.innerWidth;
    if (isRightHalf(e.clientX, box.left, width) !== isRtl()) onNext();
    else onPrev();
  };

  return (
    <div className="rw-stage" onPointerDown={press} onPointerUp={lift} onPointerCancel={lift} onPointerLeave={lift} onClick={tap} onContextMenu={(e) => e.preventDefault()}>
      {children}
    </div>
  );
}
