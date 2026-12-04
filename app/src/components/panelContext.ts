import {
  createContext,
  useContext,
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
} from "react";

export type PanelSize = "s" | "m" | "l";
const SPAN: Record<PanelSize, number> = { s: 4, m: 6, l: 12 };

export type Grid = {
  order: (id: string) => number;
  expanded: string | null;
  toggle: (id: string) => void;
  grab: (id: string, e: PointerEvent<HTMLElement>) => void;
  nudge: (id: string, e: KeyboardEvent<HTMLElement>) => void;
  big: (id: string) => boolean;
  /** The desktop layout: edges and Shift+Arrow resize. Phone, TV and Steam Deck only move panels. */
  sizable: boolean;
};

export const GridContext = createContext<Grid | null>(null);

export type PanelFrame = {
  props: {
    "data-panel": string;
    "data-size": PanelSize;
    "data-open": "true" | undefined;
    style: CSSProperties;
  };
  open: boolean;
  /** Open, or made big enough by hand to show the same detail. */
  more: boolean;
  toggle: () => void;
  sizable: boolean;
  handle: {
    onPointerDown: (e: PointerEvent<HTMLElement>) => void;
    onKeyDown: (e: KeyboardEvent<HTMLElement>) => void;
  };
};

/** What a panel needs to sit in a PanelGrid; outside one it is a plain full-width block. */
export function usePanel(id: string, fallback: PanelSize): PanelFrame | null {
  const g = useContext(GridContext);
  const phone = usePhone();
  if (!g) return null;
  const open = !phone && g.expanded === id;
  return {
    props: {
      "data-panel": id,
      "data-size": fallback,
      "data-open": open ? "true" : undefined,
      style: {
        order: g.order(id),
        "--span": open ? 12 : SPAN[fallback],
      } as CSSProperties,
    },
    open,
    more: open || (!phone && g.big(id)),
    toggle: () => {
      if (!phone) g.toggle(id);
    },
    sizable: g.sizable,
    handle: {
      onPointerDown: (e) => g.grab(id, e),
      onKeyDown: (e) => g.nudge(id, e),
    },
  };
}
import { usePhone } from "../shell/usePhonePlatform";
