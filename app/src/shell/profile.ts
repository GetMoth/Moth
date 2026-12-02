import { createContext, useContext } from "react";
import type { ProfileMenu } from "../bindings/ProfileMenu";

export type ShellProfile = { name: string; handle: string; initial: string; avatarUrl: string | null };

/** `null` until the first Settings read answers; the provider reads Rust's profile section. */
export const ProfileContext = createContext<ShellProfile | null>(null);

export function useProfile(): ShellProfile | null {
  return useContext(ProfileContext);
}

/** Rust's avatar menu (labels, icons, order); null until the first Settings read answers. */
export const ProfileMenuContext = createContext<ProfileMenu | null>(null);

export function useProfileMenu(): ProfileMenu | null {
  return useContext(ProfileMenuContext);
}
