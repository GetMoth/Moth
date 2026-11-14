import type { StatusOption } from "../../bindings/StatusOption";
import type { Status } from "../../bindings/Status";
import { t } from "../../i18n/t";

export const quickStatusOptions = (): StatusOption[] =>
  (
    [
      ["playing", t("Playing")],
      ["never", t("Never played")],
      ["finished", t("Finished")],
      ["aside", t("Set aside")],
      ["endless", t("Endless")],
      ["dropped", t("Dropped")],
    ] as const
  ).map(([status, label]) => ({ status: status as Status, label, enabled: true, icon: "", current: false }));
