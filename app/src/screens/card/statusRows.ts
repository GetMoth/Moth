import type { CardActions } from "../../bindings/CardActions";
import type { Status } from "../../bindings/Status";
import { t } from "../../i18n/t";

export type StatusRow = { icon: string; fill?: boolean; tone: string; hint: string };

export const statusRows = (): Readonly<Partial<Record<Status, StatusRow>>> => ({
  playing: { icon: "circle", fill: true, tone: "var(--k-eeeaf7, #eeeaf7)", hint: t("Started and active") },
  aside: { icon: "pause-circle", tone: "var(--k-a09ab8, #a09ab8)", hint: t("Paused. It's still there when you want it.") },
  finished: { icon: "flag-checkered", tone: "var(--k-7fd4c4, #7fd4c4)", hint: t("Credits reached. Leaves Up next and your plan.") },
  dropped: { icon: "x-circle", tone: "var(--k-e38fa0, #e38fa0)", hint: t("Final. Leaves Up next and isn't suggested again.") },
  endless: { icon: "infinity", tone: "var(--k-c9c4da, #c9c4da)", hint: t("No credits to reach. It stays in your library.") },
  never: { icon: "circle-dashed", tone: "var(--k-a09ab8, #a09ab8)", hint: t("Not started yet.") },
});

const ORDER: ReadonlyArray<Status> = ["playing", "never", "finished", "aside", "endless", "dropped"];

/** The menu's rows in the card's order; Never played only while it applies. */
export function statusChoices(options: CardActions["status_options"], current: Status) {
  return ORDER.flatMap((s) => {
    const o = options.find((x) => x.status === s);
    return o && (s !== "never" || o.enabled || s === current) ? [o] : [];
  });
}
