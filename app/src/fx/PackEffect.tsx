import { useEffect, useRef } from "react";
import { usePerfTier, usePowerSaving } from "./perf";
import { useReducedMotion } from "./useReducedMotion";
import { useThemeSpec } from "../themes";
import { mountEffect, type FxProps, type FxSlot, type Mounted } from "./pack/host";

/** A paid theme's effect for one slot, drawn by the pack's code in its sandboxed worker. Renders only a hidden anchor; the canvas goes in beside it. */
export function PackEffect({ source, slot, fx, pulse = 0, ...props }: FxProps & { source: string; slot: FxSlot; fx: string; pulse?: number }) {
  const anchor = useRef<HTMLElement>(null);
  const mounted = useRef<Mounted | null>(null);
  const pulseRef = useRef(pulse);
  const tier = usePerfTier();
  const { n, size, pad, rgb, behind, over, rim, steam, still } = props;

  useEffect(() => {
    const el = anchor.current;
    const host = el?.parentElement;
    if (!el || !host) return;
    const m = mountEffect(source, slot, host, el, { n, size, pad, rgb, behind, over, rim, steam, still }, pulseRef.current, tier, fx);
    mounted.current = m;
    return () => {
      m.dispose();
      mounted.current = null;
    };
  }, [source, slot, fx, tier, n, size, pad, rgb, behind, over, rim, steam, still]);

  useEffect(() => {
    pulseRef.current = pulse;
    mounted.current?.pulse(pulse);
  }, [pulse]);

  return <i ref={anchor} hidden />;
}

/** The current pack's effect for a slot. Under reduced motion or power saving it asks for a still frame; effects that have none draw nothing. */
export function ThemeFx({ slot, ...props }: FxProps & { slot: FxSlot }) {
  const reduced = useReducedMotion();
  const saving = usePowerSaving();
  const { effect, fxSource } = useThemeSpec();
  if (!fxSource) return null;
  return <PackEffect {...props} still={reduced || saving} source={fxSource} slot={slot} fx={effect} />;
}
