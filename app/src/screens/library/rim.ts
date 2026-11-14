import type { LibraryTile } from "../../bindings/LibraryTile";

/** Which status colour the cover's bottom rim takes: the status, or Up next for a game waiting in the queue. */
export function rimOf(t: Pick<LibraryTile, "status" | "up_next_label">): string | undefined {
  if (t.status === "wishlist") return undefined;
  if (t.status === "never" && t.up_next_label) return "up-next";
  return t.status;
}
