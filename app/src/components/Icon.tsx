import { cx } from "./cx";
export type IconProps = { name: string; fill?: boolean; size?: number; className?: string };

export function Icon({ name, fill = false, size, className }: IconProps) {
  const cls = cx(fill ? "ph-fill" : "ph", `ph-${name}`, className);
  return <i className={cls} aria-hidden="true" style={size ? { fontSize: size } : undefined} />;
}
