import type { LibraryTile } from "../../bindings/LibraryTile";
import type { DotKind } from "./StatusDot";

export function dotKind(t: LibraryTile): DotKind {
  if (t.live) return "live";
  return t.status === "wishlist" ? "wish" : t.status;
}
