import type { CSSProperties } from "react";
import { themed } from "../../components/themed";

export const pct = (f: number): string => `${(Math.min(1, Math.max(0, f)) * 100).toFixed(2)}%`;
export const tone = (color: string): CSSProperties => ({ "--tone": themed(color) }) as CSSProperties;
