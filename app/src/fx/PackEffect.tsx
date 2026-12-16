import { useEffect, useRef } from "react";
import { usePerfTier } from "./perf";
import { mountEffect, type FxProps, type FxSlot, type Mounted } from "./pack/host";

/** A paid theme's effect for one slot, drawn by the pack's code in its sandboxed worker. Renders only a hidden anchor; the canvas goes in beside it. */
export function PackEffect({ source, slot, fx, pulse = 0, ...props }: FxProps & { source: string; slot: FxSlot; fx: string; pulse?: number }) {
  const anchor = useRef<HTMLElement>(null);
  const mounted = useRef<Mounted | null>(null);
  const pulseRef = useRef(pulse);
  const tier = usePerfTier();
  const { n, size, pad, rgb, behind, over, rim, steam } = props;

  useEffect(() => {
    const el = anchor.current;
    const host = el?.parentElement;
    if (!el || !host) return;
    const m = mountEffect(source, slot, host, el, { n, size, pad, rgb, behind, over, rim, steam }, pulseRef.current, tier, fx);
    mounted.current = m;
    return () => {
      m.dispose();
      mounted.current = null;
    };
  }, [source, slot, fx, tier, n, size, pad, rgb, behind, over, rim, steam]);

  useEffect(() => {
    pulseRef.current = pulse;
    mounted.current?.pulse(pulse);
  }, [pulse]);

  return <i ref={anchor} hidden />;
}
