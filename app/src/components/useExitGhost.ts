import { useLayoutEffect, type RefObject } from "react";

const MS = 180;

function reduced() {
  return window.matchMedia?.("(prefers-reduced-motion: reduce)").matches || document.documentElement.dataset.perf === "lite" || document.documentElement.dataset.motion === "reduce";
}

/** When an overlay goes, a copy of it stays long enough to fade out, however it was closed. React has already moved on, so nothing waits for the animation. */
export function useExitGhost(ref: RefObject<HTMLElement | null>, frames: Keyframe[]) {
  useLayoutEffect(() => {
    const el = ref.current;
    return () => {
      if (!el || typeof el.animate !== "function" || reduced() || !el.isConnected) return;
      const ghost = el.cloneNode(true) as HTMLElement;
      ghost.classList.add("m-exit");
      ghost.setAttribute("aria-hidden", "true");
      ghost.removeAttribute("role");
      document.body.append(ghost);
      const from = [el, ...el.querySelectorAll<HTMLElement>("*")];
      const to = [ghost, ...ghost.querySelectorAll<HTMLElement>("*")];
      from.forEach((f, i) => {
        if (f.scrollTop) to[i]!.scrollTop = f.scrollTop;
      });
      const done = () => ghost.remove();
      ghost.animate(frames, { duration: MS, easing: "cubic-bezier(.4,0,1,1)", fill: "forwards" }).finished.then(done, done);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
}
