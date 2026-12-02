import type { RewindCopy } from "../../bindings/RewindCopy";
import { Icon } from "../../components/Icon";

export type ControlsProps = { copy: RewindCopy; playing: boolean; first: boolean; last: boolean; onToggle: () => void; onPrev: () => void; onNext: () => void; onClose: () => void };

/** Pause or play, back, on and close: 40 px squares on the desktop top bar, 44 px on the phone where only pause and close stay. */
export function Controls({ copy, playing, first, last, onToggle, onPrev, onNext, onClose }: ControlsProps) {
  const label = playing ? copy.pause : copy.play;
  return (
    <div className="rw-controls">
      <button type="button" className="rw-btn" aria-label={label} title={label} onClick={onToggle}>
        <Icon name={playing ? "pause" : "play"} />
      </button>
      <button type="button" className="rw-btn rw-btn-step" aria-label={copy.previous} title={copy.previous} disabled={first} onClick={onPrev}>
        <Icon name="arrow-up" />
      </button>
      <button type="button" className="rw-btn rw-btn-step" aria-label={copy.next} title={copy.next} disabled={last} onClick={onNext}>
        <Icon name="arrow-down" />
      </button>
      <button type="button" className="rw-btn" aria-label={copy.close} title={copy.close_title} onClick={onClose}>
        <Icon name="x" />
      </button>
    </div>
  );
}
