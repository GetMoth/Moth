import { dateIn, uiLang } from "../i18n/t";
/** "Sat 21:40", the clock the TV bar shows in place of the desktop bar's Support and profile controls. */
export function clockLabel(ms: number): string {
  const d = new Date(ms);
  const day = uiLang() === "en" ? d.toLocaleDateString("en-GB", { weekday: "short" }) : dateIn(d, { weekday: "short" });
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  return `${day} ${hh}:${mm}`;
}
