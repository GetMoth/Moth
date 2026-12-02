import { Suspense, useEffect, useState, type ReactNode } from "react";

export const FALLBACK_DELAY_MS = 150;

function Later({ delay, children }: { delay: number; children: ReactNode }) {
  const [due, setDue] = useState(false);
  useEffect(() => {
    const id = setTimeout(() => setDue(true), delay);
    return () => clearTimeout(id);
  }, [delay]);
  return due ? children : null;
}

/** Suspense whose fallback only appears after `delay` ms: a chunk that arrives sooner never flashes a placeholder. */
export function Deferred({ children, fallback = null, delay = FALLBACK_DELAY_MS }: { children: ReactNode; fallback?: ReactNode; delay?: number }) {
  return <Suspense fallback={<Later delay={delay}>{fallback}</Later>}>{children}</Suspense>;
}
