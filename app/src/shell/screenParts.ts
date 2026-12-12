import { lazyNamed, type LazyComponent } from "./lazyLoad";
import type { Screen } from "./screens";

export const Library = lazyNamed(() => import("../screens/library/Library"), "Library");
export const Year = lazyNamed(() => import("../screens/year/Year"), "Year");
export const Settings = lazyNamed(() => import("../screens/settings/Settings"), "Settings");
export const You = lazyNamed(() => import("../screens/you/You"), "You");

/** The chunks a screen needs before it can show without suspending: none for the screens in the startup bundle. */
export function screenParts(screen: Screen): ReadonlyArray<Pick<LazyComponent<never>, "preload">> {
  if (screen === "library") return [Library];
  if (screen === "year") return [Year];
  if (screen === "settings") return [Settings];
  if (screen === "you") return [You];
  return [];
}
