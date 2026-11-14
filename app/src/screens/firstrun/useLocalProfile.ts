import { useEffect, useRef, useState, type RefObject } from "react";
import { useApi } from "../../api";

/** Focuses the element once the screen is on, so Enter and Tab start from the screen's own primary control. */
export function useFocusOnEnter<T extends HTMLElement>(): RefObject<T | null> {
  const ref = useRef<T>(null);
  useEffect(() => {
    ref.current?.focus({ preventScroll: true });
  }, []);
  return ref;
}

export type LocalProfile = { name: string; handle: string; initial: string; avatarUrl: string | null };

/** The profile kept on this computer: what the Name step starts from and what the preview card shows. */
export function useLocalProfile(revision = 0): LocalProfile | null {
  const api = useApi();
  const [profile, setProfile] = useState<LocalProfile | null>(null);
  useEffect(() => {
    let live = true;
    api.getSettingsView().then(
      ({ profile: a }) => live && setProfile({ name: a.name.value, handle: (a.handle ?? "").replace(/^@/, ""), initial: a.initial, avatarUrl: a.avatar_url }),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, revision]);
  return profile;
}
