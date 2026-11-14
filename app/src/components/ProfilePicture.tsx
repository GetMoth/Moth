import { useState, type ReactNode } from "react";

/** The profile picture when there is one (and it loads), otherwise `children`, the initial. */
export function ProfilePicture({ url, children }: { url: string | null | undefined; children: ReactNode }) {
  const [failed, setFailed] = useState<string | null>(null);
  if (!url || failed === url) return <>{children}</>;
  return <img className="profile-picture" src={url} alt="" draggable={false} onError={() => setFailed(url)} />;
}
