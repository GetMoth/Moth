import { useSyncExternalStore } from "react";
import { useShell, type InboxItem } from "./context";
import { t, tp } from "../i18n/t";

export function inboxFailed(items: ReadonlyArray<InboxItem>): boolean {
  return items.some((x) => x.id.startsWith("load-failed:"));
}

export function bellLabel(n: number, failed = false): string {
  if (!n && failed) return t("Couldn't load notifications");
  return n ? tp(n, "{} notification", "{} notifications") : t("No notifications");
}

export function countText(n: number, failed = false): string {
  if (!n && failed) return t("Couldn't load");
  return n ? tp(n, "{} notification", "{} notifications") : t("No notifications");
}

export function needCount(items: ReadonlyArray<InboxItem>): number {
  return items.filter((x) => !x.info).length;
}

export function useInboxList(): ReadonlyArray<InboxItem> {
  const { inboxItems } = useShell();
  return useSyncExternalStore(inboxItems.subscribe, inboxItems.snapshot);
}
