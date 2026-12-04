import { createContext, useContext } from "react";
import type { PermissionRequest } from "../api/MothApi";

export type Overlays = {
  openSupport: () => void;
  openPublicPage: () => void;
  openRewinds: () => void;
  /** Resolves when the person may go on: at once if allowed (or already asked this session), else after the dialog. */
  ensureNotifications: (request: PermissionRequest) => Promise<void>;
  /**
   * Rust's honest line for a reminder or alert saved after "Not now" ("Saved. Moth can't notify you until..."); the
   * change's toast shows it in place of its own text, once. Null when permission was not declined just now.
   */
  takeDeclinedNote: () => string | null;
  /** Settings → Replay setup: opens first run again at Hello and shows it over the app. */
  replaySetup: () => Promise<void>;
  /** "Add an IGDB key": a game card with no length, Plan's queue line and the lengths notification open it. */
  openIgdbKey: () => void;
  /** "Type game lengths" for the queued games with no length. */
  openTypeLengths: () => void;
};

const NONE: Overlays = { openSupport: () => {}, openPublicPage: () => {}, openRewinds: () => {}, ensureNotifications: () => Promise.resolve(), takeDeclinedNote: () => null, replaySetup: () => Promise.resolve(), openIgdbKey: () => {}, openTypeLengths: () => {} };

export const OverlayContext = createContext<Overlays>(NONE);

export function useOverlays(): Overlays {
  return useContext(OverlayContext);
}
