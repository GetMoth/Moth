import { Icon } from "../../components/Icon";
import { t } from "../../i18n/t";
/** The "This device only" mark, a small icon since the 2026-12-02 redesign (its words are the tooltip and for screen readers): on the settings that do not sync, never on those that do. Words mirror `moth_core::device_settings`. */
export function DeviceChip() {
  return (
    <span className="st-device-chip" title={`${t("This device only")}. ${t("Other devices keep their own setting.")}`} data-testid="device-chip">
      <Icon name="laptop" size={14} />
      <span className="m-sr-only">{t("This device only")}</span>
    </span>
  );
}
