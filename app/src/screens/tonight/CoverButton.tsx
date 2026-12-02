import type { CSSProperties } from "react";
import { CoverArt } from "../../components/CoverArt";
import { t } from "../../i18n/t";

export type CoverButtonProps = {
  name: string;
  appid: string;
  label?: string;
  title?: string;
  filter?: string;
  ring?: string;
  disabled?: boolean;
  className?: string;
  style?: CSSProperties;
  onClick?: () => void;
  /** Extra attributes: focus key, pad-skip. */
  attrs?: Record<string, string | undefined>;
};

export function CoverButton({ name, appid, label, title, filter, ring, disabled, className, style, onClick, attrs }: CoverButtonProps) {
  return (
    <button
      type="button"
      className={className ? `tn-cover ${className}` : "tn-cover"}
      aria-label={label ?? t("Open {}", name)}
      title={title}
      disabled={disabled}
      onClick={onClick}
      {...attrs}
      style={{ filter, boxShadow: ring, ...style }}
    >
      <CoverArt name={name} appid={appid} />
    </button>
  );
}
