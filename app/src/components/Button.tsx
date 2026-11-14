import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";
import { cx } from "./cx";
import { Icon } from "./Icon";

type Common = {
  variant?: "primary" | "secondary" | "ghost";
  size?: "md" | "sm" | "xs";
  icon?: string;
  iconFill?: boolean;
};

type Labelled = Common & { iconOnly?: false; children: ReactNode };
type IconOnly = Common & { iconOnly: true; icon: string; "aria-label": string; children?: undefined };

export type ButtonProps = (Labelled | IconOnly) & Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children"> & { ref?: Ref<HTMLButtonElement> };

export function Button({ variant = "secondary", size = "md", icon, iconFill, iconOnly, className, type = "button", children, ...rest }: ButtonProps) {
  const cls = cx("btn", `btn-${variant}`, size !== "md" && `btn-${size}`, iconOnly && "btn-icon", className);
  return (
    <button type={type} className={cls} {...rest}>
      {icon && <Icon name={icon} fill={iconFill} />}
      {children}
    </button>
  );
}
