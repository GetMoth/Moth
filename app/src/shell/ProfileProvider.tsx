import { useContext, useEffect, useState, type ReactNode } from "react";
import { ApiContext } from "../api/context";
import type { ProfileMenu } from "../bindings/ProfileMenu";
import { ProfileContext, ProfileMenuContext, type ShellProfile } from "./profile";
import { ShellContext } from "./context";

/** Reads the local profile from the Settings view; every data change (`revision`) refreshes it. */
export function ProfileProvider({ children }: { children: ReactNode }) {
  const api = useContext(ApiContext);
  const revision = useContext(ShellContext)?.revision ?? 0;
  const [profile, setProfile] = useState<ShellProfile | null>(null);
  const [menu, setMenu] = useState<ProfileMenu | null>(null);

  useEffect(() => {
    if (!api) return;
    let live = true;
    api.getSettingsView().then(
      ({ profile: a }) => {
        if (!live) return;
        setProfile(a.avatar_url || a.initial ? { name: a.name.value, handle: (a.handle ?? "").replace(/^@/, ""), initial: a.initial, avatarUrl: a.avatar_url } : null);
        setMenu(a.menu);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, revision]);

  return (
    <ProfileContext.Provider value={profile}>
      <ProfileMenuContext.Provider value={menu}>{children}</ProfileMenuContext.Provider>
    </ProfileContext.Provider>
  );
}
