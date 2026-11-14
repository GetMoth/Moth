import type { AvatarMenuItem, AvatarMenuProps } from "./AvatarMenu";
import { useProfileMenu } from "./profile";
import { useShell } from "./context";
import { useOverlays } from "./overlayContext";

/** Presentation only: the accent each entry is drawn in. The labels, icons and order are Rust's `AvatarMenu`. */
const COLOURS: Record<string, string> = { support: "var(--k-e7a6d8, #e7a6d8)" };
const DEFAULT_COLOUR = "var(--k-c3aeff, #c3aeff)";

export function useAvatarMenuItems({ mobile, headerHasSearch = true, onSupport, onPublicPage }: AvatarMenuProps, skip: ReadonlyArray<string> = []): ReadonlyArray<AvatarMenuItem> {
  const shell = useShell();
  const overlays = useOverlays();
  const menu = useProfileMenu();
  const { hide } = shell.profile;

  const run: Record<string, () => void> = {
    search: shell.palette.show,
    year: () => shell.go("year"),
    rewinds: overlays.openRewinds,
    public_page: onPublicPage,
    settings: () => shell.go("settings"),
    support: onSupport,
  };
  return (menu?.items ?? [])
    .filter((i) => !skip.includes(i.id) && (mobile || !headerHasSearch || !i.mobile_only))
    .map((i) => ({
      id: i.id,
      label: i.label,
      icon: i.icon,
      color: COLOURS[i.id] ?? DEFAULT_COLOUR,
      run: () => {
        hide();
        run[i.id]?.();
      },
    }));
}

