import type { LiveStatus } from "./bindings/LiveStatus";
import { t } from "./i18n/t";

export function liveLine(status: LiveStatus): string {
  if (!status.alive) return t("Game detection isn't running.");
  const names = status.open_sessions.map((s) => s.name);
  return names.length ? t("Recording {}.", names.join(", ")) : t("Running. No game is being recorded.");
}
