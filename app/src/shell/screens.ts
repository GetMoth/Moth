import { t } from "../i18n/t";

export type Screen = "tonight" | "library" | "year" | "settings" | "you";
export type NavScreen = Exclude<Screen, "settings" | "you">;

export const nav = (): ReadonlyArray<{ id: NavScreen; label: string; icon: string }> => [
  { id: "tonight", label: t("Plan"), icon: "moon-stars" },
  { id: "library", label: t("Library"), icon: "books" },
  { id: "year", label: t("Stats"), icon: "chart-line-up" },
];

export const screenTitle = (screen: Screen): string => ({ tonight: t("Plan"), library: t("Library"), year: t("Stats"), settings: t("Settings"), you: t("You") })[screen];

const ALL: ReadonlyArray<string> = ["tonight", "library", "year", "settings", "you"];

export function isScreen(v: string | null | undefined): v is Screen {
  return !!v && ALL.includes(v);
}
