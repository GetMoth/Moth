import type { CSSProperties } from "react";
import { Icon } from "../components/Icon";
import { ProfilePicture } from "../components/ProfilePicture";
import { useProfile, useProfileMenu } from "./profile";
import { useShell } from "./context";
import { bellLabel, needCount, useInboxList } from "./inboxText";
import { useAvatarMenuItems } from "./useAvatarMenuItems";
import { t } from "../i18n/t";

export type AvatarMenuProps = { mobile: boolean; headerHasSearch?: boolean; onSupport: () => void; onPublicPage: () => void };

export type AvatarMenuItem = { id: string; label: string; icon: string; color: string; run: () => void };

export function AvatarMenuPanel({ label, who, sub, items }: { label: string; who: string; sub: string; items: ReadonlyArray<AvatarMenuItem> }) {
  return (
    <div role="menu" aria-label={label} className="m-profile-menu">
      <div className="m-profile-who">
        <span>{who}</span>
        <span>{sub}</span>
      </div>
      {items.map((o) => (
        <button key={o.id} type="button" role="menuitem" style={{ "--ic": o.color } as CSSProperties} onClick={o.run}>
          <Icon name={o.icon} size={17} className="m-profile-icon" />
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function AvatarMenu(props: AvatarMenuProps) {
  const shell = useShell();
  const me = useProfile();
  const menu = useProfileMenu();
  const items = useAvatarMenuItems(props);
  const { open, toggle, hide } = shell.profile;
  const needs = useInboxList();
  const nNeeds = needCount(needs);

  if (props.mobile) {
    const label = nNeeds ? t("You, {}", bellLabel(nNeeds)) : t("You");
    return (
      <div className="m-profile">
        <button type="button" className="m-avatar" aria-label={label} title={t("You")} aria-current={shell.screen === "you" ? "page" : undefined} onClick={() => shell.go("you")}>
          {me ? <ProfilePicture url={me.avatarUrl}>{me.initial}</ProfilePicture> : <Icon name="user" size={18} />}
        </button>
        {nNeeds > 0 && <span className="m-avatar-badge" aria-hidden="true">{nNeeds}</span>}
      </div>
    );
  }

  return (
    <div className="m-profile">
      <button type="button" className="m-avatar" aria-label={t("Your profile")} title={t("Your profile")} aria-haspopup="menu" aria-expanded={open} onClick={toggle}>
        {me ? <ProfilePicture url={me.avatarUrl}>{me.initial}</ProfilePicture> : <Icon name="user" size={18} />}
      </button>
      {open && menu && (
        <>
          <div className="m-scrim m-scrim-profile" onClick={hide} />
          <AvatarMenuPanel label={menu.aria_label} who={menu.who} sub={menu.sub} items={items} />
        </>
      )}
    </div>
  );
}
