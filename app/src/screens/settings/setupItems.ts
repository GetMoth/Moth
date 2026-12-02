import type { DeviceEntry } from "../../bindings/DeviceEntry";
import type { PermissionState } from "../../bindings/PermissionState";
import type { StoreRow } from "../../bindings/StoreRow";
import { t } from "../../i18n/t";

export type SetupTarget = { kind: "go"; tab: string; section: string } | { kind: "allow" };

export type SetupItem = { id: string; reason: string; cta: string; optional: boolean; target: SetupTarget };

export type SetupInput = {
  phone: boolean;
  bannerShown: boolean;
  stores: ReadonlyArray<Pick<StoreRow, "id" | "connected" | "key_field">>;
  devices: ReadonlyArray<Pick<DeviceEntry, "label">>;
  folderMissing: boolean | null;
  notifications: PermissionState | null;
  priceKeySaved: boolean | null;
};

export function setupItems(i: SetupInput): SetupItem[] {
  const paired = i.devices.some((d) => d.label === "");
  const out: SetupItem[] = [];
  const go = (tab: string, section: string): SetupTarget => ({ kind: "go", tab, section });
  if (i.phone && !paired) out.push({ id: "computer", reason: t("No computer is paired yet."), cta: t("Pair your computer"), optional: false, target: go("devices", "devices") });
  if (!i.phone && !i.stores.some((s) => s.connected)) out.push({ id: "store", reason: t("No store is connected yet."), cta: t("Connect a store"), optional: false, target: go("stores", "stores") });
  const steam = i.stores.find((s) => s.id === "steam");
  if (!i.phone && steam?.connected && steam.key_field && !steam.key_field.saved) out.push({ id: "steam-key", reason: t("Steam is connected, but there is no Steam key."), cta: t("Add your Steam key"), optional: false, target: go("stores", "stores") });
  if (!i.phone && !paired) out.push({ id: "device", reason: t("No other device is paired."), cta: t("Pair a device"), optional: false, target: go("devices", "devices") });
  if (i.folderMissing) out.push({ id: "folder", reason: t("Device sync has no folder."), cta: t("Choose a sync folder"), optional: false, target: go("devices", "sync") });
  if (i.notifications === "unasked" && !i.bannerShown) out.push({ id: "notifications", reason: t("Notifications are not allowed yet."), cta: t("Allow notifications"), optional: false, target: { kind: "allow" } });
  if (!i.phone && i.priceKeySaved === false) out.push({ id: "price-key", reason: t("Prices need a key."), cta: t("Add a price key"), optional: true, target: go("stores", "prices") });
  return out;
}
