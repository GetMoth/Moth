import { t } from "../../i18n/t";

export type YearTabId = "overview" | "time" | "games" | "collection" | "platforms" | "taste";

export const tabs = () =>
  [
    { id: "overview", label: t("Overview") },
    { id: "time", label: t("Time") },
    { id: "games", label: t("Games") },
    { id: "collection", label: t("Collection") },
    { id: "platforms", label: t("Stores") },
    { id: "taste", label: t("Genres") },
  ] as const;

const TAB_IDS: ReadonlyArray<YearTabId> = ["overview", "time", "games", "collection", "platforms", "taste"];

/** A tab id asked for from outside (Settings -> Review); anything unknown opens Overview. */
export function yearTabOf(id: string | null): YearTabId {
  return TAB_IDS.find((tab) => tab === id) ?? "overview";
}
