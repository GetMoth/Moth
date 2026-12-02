import { Icon } from "../../components/Icon";
import { useReducedMotion } from "../../fx/useReducedMotion";
import { LOOPS, STILLS } from "./previewFiles";

/** A theme card's picture: the still, and the recording-card loop over it while `playing`. */
export function ThemePreview({ theme, playing, locked }: { theme: string; playing: boolean; locked: boolean }) {
  const still = useReducedMotion();
  const loop = !still && playing ? LOOPS[theme] : undefined;
  return (
    <span className="st-card-prev" data-still="" data-playing={loop ? "" : undefined} aria-hidden="true">
      <img src={STILLS[theme]} alt="" loading="lazy" decoding="async" draggable={false} />
      {loop && <img className="st-card-loop" src={loop} alt="" decoding="async" draggable={false} />}
      {locked && (
        <span className="st-card-lock">
          <Icon name="lock-simple" size={14} />
        </span>
      )}
    </span>
  );
}
