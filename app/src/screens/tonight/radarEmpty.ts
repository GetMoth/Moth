import type { RadarView } from "../../bindings/RadarView";

/** Design mock: `?wishlist=empty` shows the panel before anything is wishlisted. */
export const wishlistEmpty = (): boolean => typeof location !== "undefined" && new URLSearchParams(location.search).get("wishlist") === "empty";

export const radarEmpty = (radar: RadarView): boolean => wishlistEmpty() || (radar.items.length === 0 && radar.more.length === 0);
