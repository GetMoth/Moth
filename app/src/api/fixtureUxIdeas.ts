import type { SyncFailureView } from "../bindings/SyncFailureView";
import type { SyncProblems } from "../bindings/SyncProblems";

/** DEV only: scenes for Notifications › Recent changes and the last sync's problems, which the generated fixtures don't carry. */

/** `?recent=1`: five changes in Notifications › Recent changes, as if made over the last hour. Their tokens are long gone, so Undo answers the real "too old" message. */
export function seedRecentChanges(remember: (text: string, tokens: ReadonlyArray<string>, at: number) => void): void {
  if (typeof location === "undefined" || !new URLSearchParams(location.search).get("recent")) return;
  const min = 60_000;
  const now = Date.now();
  const seed: Array<[string, number]> = [
    ["Hid Dead Cells from Library.", 52 * min],
    ["Removed Disco Elysium from Queue.", 31 * min],
    ["Changed the cover of Outer Wilds.", 18 * min],
    ["Hollow Knight: Silksong is now Playing.", 6 * min],
    ["Deleted Hades (1h 20m).", 0.5 * min],
  ];
  seed.forEach(([text, ago], i) => remember(text, [`seed-${i}`], now - ago));
}

/** `?syncfail=problems`: the last sync's three problems, each with its next step, kept until a sync goes through clean. */
export function lastSyncProblems(): SyncProblems | null {
  if (typeof location === "undefined" || new URLSearchParams(location.search).get("syncfail") !== "problems") return null;
  const failures: SyncFailureView[] = [
    { step: "reach", reason: "folder_missing", via: "folder", via_label: "Folder", device: null, detail: null, chip: { label: "Couldn't reach", tone: "late" }, text: "The sync folder isn't reachable.", fix: { action: "pick_folder", label: "Choose the folder again" } },
    { step: "receive", reason: "file_damaged", via: "folder", via_label: "Folder", device: "db", detail: null, chip: { label: "Couldn't receive", tone: "late" }, text: "The other device's file is damaged.", fix: { action: "ask_resend", label: "Ask Mira's phone to send again" } },
    { step: "receive", reason: "unpaired", via: "folder", via_label: "Folder", device: "dc", detail: null, chip: { label: "Couldn't receive", tone: "late" }, text: "It isn't paired with this device any more.", fix: { action: "pair_again", label: "Pair again" } },
  ];
  return { title: "Last sync had 3 problems", when: "Today, 21:04", failures };
}
