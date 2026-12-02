import "../styles/fx.css";
import { MothSwarm } from "./MothSwarm";
import { t } from "../i18n/t";

export type FlareProps = {
  variant?: "idle" | "live" | "badge";
  label?: string;
};

export function Flare({ variant = "idle", label }: FlareProps) {
  if (variant === "badge") {
    return (
      <span className="fx-flare-badge" role="img" aria-label={label ?? t("New")}>
        <MothSwarm pad={10} n={7} size={0.8} />
        <span className="fx-flare-dot" />
      </span>
    );
  }
  return <span className={variant === "live" ? "flare flare-live" : "flare"} {...(label ? { role: "img", "aria-label": label } : { "aria-hidden": true })} />;
}
