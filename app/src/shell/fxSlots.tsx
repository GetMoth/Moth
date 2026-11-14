import type { CSSProperties } from "react";
import { Flare, MarkSwarm } from "../fx";

export function LiveDot({ active }: { active: boolean }) {
  if (active) return <Flare variant="live" />;
  return <span className="flare" aria-hidden="true" style={{ background: "var(--color-neutral-500)", boxShadow: "none" }} />;
}

export function NotifyBadge({ label, style }: { label: string; style?: CSSProperties }) {
  return (
    <span className="m-badge" style={style}>
      <Flare variant="badge" label={label} />
    </span>
  );
}

export function SplashMark() {
  return <MarkSwarm intro />;
}
