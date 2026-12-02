import { useRef, type ReactNode } from "react";
import { Icon } from "../components/Icon";
import "../styles/tv-pickers.css";
import { useLineNav } from "./useLineNav";

export type Chip = { value: string; label: string; icon?: string; lead?: ReactNode; /** Picking it opens something else, so it never shows as chosen. */ opens?: boolean };

export type ChipRowProps = { label: string; chips: ReadonlyArray<Chip>; value: string; onPick: (value: string) => void };

/** One choice from a few, as large chips in a row (frame 1n: Game, Where). Left and right move along it. */
export function ChipRow({ label, chips, value, onPick }: ChipRowProps) {
  const root = useRef<HTMLDivElement>(null);
  useLineNav(root, "x");
  return (
    <div ref={root} className="pad-chips" role="radiogroup" aria-label={label}>
      {chips.map((c) => (
        <button key={c.value} type="button" role="radio" aria-checked={!c.opens && c.value === value} data-line-item="" className="pad-chip" onClick={() => onPick(c.value)}>
          {c.lead}
          {c.icon && <Icon name={c.icon} />}
          <span className="pad-chip-text">{c.label}</span>
        </button>
      ))}
    </div>
  );
}
