import { dateIn, uiLang } from "../i18n/t";
/** "21:40", or nothing for a time that cannot be read. */
export function hhmm(at: string | number): string {
  const d = new Date(at);
  if (Number.isNaN(d.getTime())) return "";
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** "Sat 21:40", the clock the TV bar shows in place of the desktop bar's Support and profile controls. */
export function clockLabel(ms: number): string {
  const d = new Date(ms);
  const day = uiLang() === "en" ? d.toLocaleDateString("en-GB", { weekday: "short" }) : dateIn(d, { weekday: "short" });
  return `${day} ${hhmm(ms)}`;
}
