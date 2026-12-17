import type { PairingView } from "../bindings/PairingView";
import type { MothApi } from "./MothApi";

/**
 * Pairing for the dev fixture. Every view is `moth_core::pairing::view` generated (fixtures/pairing/*.json, written by
 * moth-core's `fixture_pairing` test). `?scene=pair-<name>` makes the dialog open on that frame: choose, showing, expired,
 * connecting, merge, merge-waiting, paired, wrong, unreachable, already-paired, self-scan, too-many-tries, cancelled, dropped, and the phone's `camera`, `denied`
 * and `typed` screens (phone width) and the Deck keypad (`?tv=1`). Typed codes: K7QM-2XDF joins; ZZZZ-ZZZZ is this device's own,
 * AAAA-AAAA is already paired, BBBB-BBBB cannot be reached, anything else is wrong. A typed address joins when it is a
 * local IPv4 address and is refused otherwise. Folder pairing (`folderPairing*`) uses the folder_* frames: showing finishes
 * on the next poll; a typed K7QM-2XDF joins, BBBB-BBBB finds no code in the folder, anything else is wrong. Only imported
 * behind `import.meta.env.DEV`.
 */

const files = import.meta.glob<unknown>("./fixtures/pairing/*.json", { eager: true, import: "default" });

type Name = "choose" | "showing" | "expired" | "connecting" | "merge" | "merge_waiting" | "paired" | "wrong" | "unreachable" | "already_paired" | "self_scan" | "too_many_tries" | "cancelled" | "dropped" | FolderName;
type FolderName = "folder_choose" | "folder_showing" | "folder_connecting" | "folder_paired" | "folder_joined" | "folder_no_code" | "folder_missing" | "folder_cancelled" | "folder_wrong";

function load(name: Name): PairingView {
  const found = files[`./fixtures/pairing/${name}.json`];
  if (!found) throw new Error(`fixture scene pairing/${name} is missing; run moth-core's tests`);
  return structuredClone(found) as PairingView;
}

function scene(): string | null {
  return typeof location === "undefined" ? null : new URLSearchParams(location.search).get("scene");
}

const START: Record<string, Name> = {
  "pair-choose": "choose",
  "pair-showing": "showing",
  "pair-expired": "expired",
  "pair-connecting": "connecting",
  "pair-merge": "merge",
  "pair-merge-waiting": "merge_waiting",
  "pair-paired": "paired",
  "pair-wrong": "wrong",
  "pair-unreachable": "unreachable",
  "pair-already-paired": "already_paired",
  "pair-self-scan": "self_scan",
  "pair-too-many-tries": "too_many_tries",
  "pair-cancelled": "cancelled",
  "pair-dropped": "dropped",
};

const TYPED: Record<string, Name> = { ZZZZZZZZ: "self_scan", AAAAAAAA: "already_paired", BBBBBBBB: "unreachable" };

export function pairingFixture(): Pick<MothApi, "pairingOpen" | "pairingStatus" | "pairingJoin" | "pairingAct" | "scanPairingCode" | "openCameraSettings" | "pairingOnWifi" | "openWifiSettings" | "folderPairingOpen" | "folderPairingShow" | "folderPairingJoin" | "folderPairingStatus" | "folderPairingCancel"> {
  const wanted = scene();
  let current: PairingView | null = null;
  let next: Name | null = null;
  const set = (name: Name | null) => {
    current = name ? load(name) : null;
    return current;
  };
  return {
    pairingOpen: (mode) => Promise.resolve(set(START[wanted ?? ""] ?? (mode === "show" ? "showing" : "choose"))),
    pairingStatus: () => {
      if (next) {
        const target = next;
        next = null;
        set(target);
      }
      return Promise.resolve(current);
    },
    pairingJoin: (text) => {
      const code = text.replace(/[^0-9A-Za-z]/g, "").toUpperCase();
      const scanned = text.startsWith("moth-pair:");
      const target: Name = scanned || code === "K7QM2XDF" ? "merge" : (TYPED[code] ?? "wrong");
      if (target === "merge") {
        next = target;
        return Promise.resolve(set("connecting"));
      }
      return Promise.resolve(set(target));
    },
    pairingAct: (action) => {
      if (action.startsWith("address:")) {
        if (!/^(10|127|192\.168|172\.(1[6-9]|2\d|3[01]))\.[\d.]+(:\d+)?$/.test(action.slice(8))) {
          return Promise.reject(new Error("That isn't a local address. Type the one shown under the code on the other device."));
        }
        next = "merge";
        return Promise.resolve(set("connecting"));
      }
      switch (action) {
        case "combine":
          return Promise.resolve(set("paired"));
        case "new_code":
        case "back_to_code":
          return Promise.resolve(set("showing"));
        case "retry":
          next = "merge";
          return Promise.resolve(set("connecting"));
        case "back":
          return Promise.resolve(set("choose"));
        default:
          return Promise.resolve(set(null));
      }
    },
    scanPairingCode: () => Promise.resolve(wanted === "pair-denied" ? { available: true, text: null, denied: true } : { available: true, text: "moth-pair:1?c=K7QM2XDF&a=192.168.1.20:51734", denied: false }),
    openCameraSettings: () => Promise.resolve(),
    pairingOnWifi: () => Promise.resolve(wanted !== "pair-nowifi"),
    openWifiSettings: () => Promise.resolve(),
    folderPairingOpen: () => Promise.resolve(set("folder_choose")),
    folderPairingShow: () => {
      next = "folder_paired";
      return Promise.resolve(set("folder_showing"));
    },
    folderPairingJoin: (code) => {
      const typed = code.replace(/[^0-9A-Za-z]/g, "").toUpperCase();
      if (typed === "K7QM2XDF") next = "folder_joined";
      else next = typed === "BBBBBBBB" ? "folder_no_code" : "folder_wrong";
      return Promise.resolve(set("folder_connecting"));
    },
    folderPairingStatus: () => {
      if (next) {
        const target = next;
        next = null;
        set(target);
      }
      return Promise.resolve(current);
    },
    folderPairingCancel: () => Promise.resolve(set(null)),
  };
}
