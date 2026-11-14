import { t } from "../i18n/t";

export type Screen = "tonight" | "library" | "year" | "settings" | "you";
export type NavScreen = Exclude<Screen, "settings" | "you">;

export const nav = (): ReadonlyArray<{ id: NavScreen; label: string; icon: string }> => [
  { id: "tonight", label: t("Tonight"), icon: "moon-stars" },
  { id: "library", label: t("Library"), icon: "books" },
  { id: "year", label: t("Year"), icon: "chart-line-up" },
];

const ALL: ReadonlyArray<string> = ["tonight", "library", "year", "settings", "you"];

export function isScreen(v: string | null | undefined): v is Screen {
  return !!v && ALL.includes(v);
}
