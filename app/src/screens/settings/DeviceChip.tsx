import { t } from "../../i18n/t";
/** The v22 "This device only" chip: on the settings that do not sync, never on those that do. Words mirror `moth_core::device_settings`. */
export function DeviceChip() {
  return (
    <span className="st-device-chip" title={t("Other devices keep their own setting.")} data-testid="device-chip">
      {t("This device only")}
    </span>
  );
}
