import { useEffect, useRef, type CSSProperties, type KeyboardEvent } from "react";
import { Icon } from "../components/Icon";
import { ProfilePicture } from "../components/ProfilePicture";
import { useProfile, useProfileMenu } from "./profile";
import { useShell } from "./context";
import { bellLabel, needCount, useInboxList } from "./inboxText";
import { useAvatarMenuItems } from "./useAvatarMenuItems";
import { useReturnFocus } from "./useReturnFocus";
import { t } from "../i18n/t";

export type AvatarMenuProps = { mobile: boolean; headerHasSearch?: boolean; onSupport: () => void; onPublicPage: () => void };

export type AvatarMenuItem = { id: string; label: string; icon: string; color: string; run: () => void };

const MENU_KEYS: Record<string, (i: number, n: number) => number> = {
  ArrowDown: (i, n) => (i + 1) % n,
  ArrowUp: (i, n) => (i <= 0 ? n - 1 : i - 1),
  Home: () => 0,
  End: (_i, n) => n - 1,
};

function moveInMenu(e: KeyboardEvent<HTMLDivElement>) {
  const step = MENU_KEYS[e.key];
  if (!step) return;
  e.preventDefault();
  const list = [...e.currentTarget.querySelectorAll<HTMLElement>('[role="menuitem"]')];
  list[step(list.indexOf(document.activeElement as HTMLElement), list.length)]?.focus();
}

export function AvatarMenuPanel({ label, who, sub, items }: { label: string; who: string; sub: string; items: ReadonlyArray<AvatarMenuItem> }) {
  return (
    <div role="menu" aria-label={label} className="m-profile-menu" onKeyDown={moveInMenu}>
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
  const anchor = useRef<HTMLDivElement>(null);
  const shown = !props.mobile && open && !!menu;
  useReturnFocus(shown, anchor, ".m-avatar", '[role="menu"]');
  useEffect(() => {
    if (shown) anchor.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus({ preventScroll: true });
  }, [shown]);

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
    <div ref={anchor} className="m-profile">
      <button type="button" className="m-avatar" aria-label={t("Profile")} title={t("Profile")} aria-haspopup="menu" aria-expanded={open} onClick={toggle}>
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
