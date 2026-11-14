import { dateIn, t, uiLang } from "../i18n/t";
const dow = () => [t("Sun"), t("Mon"), t("Tue"), t("Wed"), t("Thu"), t("Fri"), t("Sat")];
const mon = () => [t("Jan"), t("Feb"), t("Mar"), t("Apr"), t("May"), t("Jun"), t("Jul"), t("Aug"), t("Sep"), t("Oct"), t("Nov"), t("Dec")];

const two = (n: number) => String(n).padStart(2, "0");
const parse = (iso: string) => {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(y!, m! - 1, d!);
};
const format = (d: Date) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;

/** Today as `YYYY-MM-DD` in the viewer's own time zone. The one call a page makes, so every function below takes its date as an argument. */
export const localToday = (now: Date = new Date()): string => format(now);

export function addDays(iso: string, days: number): string {
  const d = parse(iso);
  d.setDate(d.getDate() + days);
  return format(d);
}

const en = () => uiLang() === "en";
export const weekdayOf = (iso: string): string => (en() ? dow()[parse(iso).getDay()]! : dateIn(parse(iso), { weekday: "short" }));
export const dayMonth = (iso: string): string => (en() ? `${parse(iso).getDate()} ${mon()[parse(iso).getMonth()]}` : dateIn(parse(iso), { day: "numeric", month: "short" }));
export const weekdayDay = (iso: string): string => (en() ? `${weekdayOf(iso)} ${parse(iso).getDate()}` : dateIn(parse(iso), { weekday: "short", day: "numeric" }));
export const longDay = (iso: string): string => (en() ? `${weekdayOf(iso)} ${dayMonth(iso)}` : dateIn(parse(iso), { weekday: "short", day: "numeric", month: "short" }));

export function minutesLabel(minutes: number): string {
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  if (h === 0) return t("{}m", m);
  return m === 0 ? t("{}h", h) : t("{}h {}m", h, m);
}

export const clockLabel = (minutes: number): string => `${two(Math.floor(minutes / 60))}:${two(minutes % 60)}`;

/** The days of the week starting on `start` that the last-seven row does not already show, newest first. */
export function earlierDays(start: string, today: string): string[] {
  const edge = addDays(today, -7);
  return Array.from({ length: 7 }, (_, i) => addDays(start, 6 - i)).filter((d) => d <= edge);
}

const DAY_MS = 86_400_000;
const NO_TIME = "00:00";

/** Whole days since 1970-01-01 for a `YYYY-MM-DD` date, free of time zones and daylight saving. */
export function dayNumber(iso: string): number {
  const [y, m, d] = iso.split("-").map(Number);
  return Math.round(Date.UTC(y!, m! - 1, d!) / DAY_MS);
}

export function isoFromDayNumber(n: number): string {
  const d = new Date(n * DAY_MS);
  return `${d.getUTCFullYear()}-${two(d.getUTCMonth() + 1)}-${two(d.getUTCDate())}`;
}

export const dateOf = (value: string): string => value.split("T")[0] ?? "";

export function minutesOfDay(value: string): number {
  const [h = 0, m = 0] = (value.split("T")[1] ?? NO_TIME).split(":").map(Number);
  return h * 60 + m;
}

export const withDate = (value: string, date: string): string => `${date}T${clockLabel(minutesOfDay(value))}`;
export const withMinutes = (value: string, minutes: number): string => `${dateOf(value)}T${clockLabel(minutes)}`;
