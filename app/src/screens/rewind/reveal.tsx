import { createElement, type CSSProperties, type ElementType, type HTMLAttributes, type ReactNode } from "react";
import { cx } from "../../components/cx";
import { useReveal, type RevealKind } from "./revealUtil";

export type RevealProps = Omit<HTMLAttributes<HTMLElement>, "className" | "style" | "children"> & {
  kind?: RevealKind;
  /** Seconds before the entrance starts. */
  delay?: number;
  as?: ElementType;
  className?: string;
  style?: CSSProperties;
  children?: ReactNode;
};

export function Reveal({ kind = "rise", delay = 0, as = "div", className, style, children, ...rest }: RevealProps) {
  const attrs = useReveal(kind, delay, style);
  return createElement(as, { ...rest, ...attrs, className: cx(attrs.className, className) }, children);
}
