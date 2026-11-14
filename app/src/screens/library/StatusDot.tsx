export type DotKind = "live" | "playing" | "queue" | "endless" | "finished" | "aside" | "dropped" | "wish" | "never" | "hidden" | "notgame";

export function StatusDot({ kind, label }: { kind: DotKind; label?: string }) {
  return <span className="lb-dot" data-kind={kind} role={label ? "img" : undefined} aria-label={label} title={label} aria-hidden={label ? undefined : true} />;
}
