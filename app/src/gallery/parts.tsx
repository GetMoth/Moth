import type { CSSProperties, ReactNode } from "react";

export function Row({ label, children, gap = 12, align = "center" }: { label?: string; children: ReactNode; gap?: number; align?: "center" | "flex-start" }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
      {label && <div className="t-meta" style={{ color: "var(--c-text-3)" }}>{label}</div>}
      <div style={{ display: "flex", flexWrap: "wrap", alignItems: align, gap }}>{children}</div>
    </div>
  );
}

export function Stage({ height, children }: { height: number; children: ReactNode }) {
  const style: CSSProperties = { position: "relative", height, transform: "translateZ(0)", overflow: "hidden", borderRadius: 14, boxShadow: "inset 0 0 0 1px var(--c-hairline)" };
  return <div style={style}>{children}</div>;
}
