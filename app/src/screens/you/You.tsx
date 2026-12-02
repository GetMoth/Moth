import { useState, type CSSProperties } from "react";
import { Icon } from "../../components/Icon";
import { ProfilePicture } from "../../components/ProfilePicture";
import { useProfile, useProfileMenu } from "../../shell/profile";
import { useAvatarMenuItems } from "../../shell/useAvatarMenuItems";
import { useShell } from "../../shell/context";
import { InboxPanel } from "../../shell/Inbox";
import { countText, inboxFailed, needCount, useInboxList } from "../../shell/inboxText";
import { useOverlays } from "../../shell/overlayContext";
import { useSettings } from "../settings/useSettings";
import { themed } from "../../components/themed";
import { t } from "../../i18n/t";

const NOT_ON_PHONE = ["search", "year", "settings", "support"];

/** The page behind the avatar (Moth Phone.dc.html 7b): who you are, what needs you, and the rest of the profile menu. */
export function You({ onBack }: { onBack: () => void }) {
  const shell = useShell();
  const me = useProfile();
  const menu = useProfileMenu();
  const overlays = useOverlays();
  const needs = useInboxList();
  const [showNeeds, setShowNeeds] = useState(false);
  const settings = useSettings().view;
  const items = useAvatarMenuItems({ mobile: true, onSupport: overlays.openSupport, onPublicPage: overlays.openPublicPage }, NOT_ON_PHONE);

  return (
    <section className="m-page m-you" aria-label={t("You")}>
      <div className="m-you-head">
        <button type="button" className="btn btn-ghost btn-icon" aria-label={t("Back")} onClick={onBack}>
          <Icon name="caret-left" size={20} />
        </button>
        <h1 className="t-h2">{t("You")}</h1>
      </div>
      <div className="m-you-card">
        <span className="m-you-avatar">{me ? <ProfilePicture url={me.avatarUrl}>{me.initial}</ProfilePicture> : <Icon name="user" size={22} />}</span>
        <div className="m-you-who">
          <strong>{menu?.who ?? t("This phone")}</strong>
          <span>{menu?.sub ?? ""}</span>
        </div>
      </div>
      <div className="m-you-group">
      <button type="button" className="m-you-row" aria-expanded={showNeeds} onClick={() => setShowNeeds((v) => !v)}>
        <Icon name="bell" size={18} />
        <span>{t("Notifications")}</span>
        <span className="m-you-count" data-has-items={needCount(needs) > 0}>{needCount(needs) || countText(0, inboxFailed(needs))}</span>
        <Icon name="caret-right" size={16} />
      </button>
      {showNeeds && (
        <div className="m-static">
          <InboxPanel items={needs} />
        </div>
      )}
      {items.map((i) => (
        <button key={i.id} type="button" className="m-you-row" style={{ "--ic": themed(i.color) } as CSSProperties} onClick={i.run}>
          <Icon name={i.icon} size={18} className="m-profile-icon" />
          <span>{i.label}</span>
          <Icon name="caret-right" size={16} />
        </button>
      ))}
      </div>
      {settings ? (
        <nav className="m-you-group" aria-label={t("Settings")}>
          <span className="m-you-label">{settings.title}</span>
          {settings.nav.map((g) => (
            <button key={g.id} type="button" className="m-you-row" data-group={g.id} onClick={() => shell.go("settings", { tab: g.id })}>
              <Icon name={g.icon} size={18} />
              <span>{g.title}</span>
              {g.alert && <span className="st-nav-dot"><span className="m-sr-only">{g.alert}</span></span>}
              <Icon name="caret-right" size={16} />
            </button>
          ))}
          {settings.computer_note && (
            <p className="m-you-note">
              <Icon name="desktop" size={16} />
              {settings.computer_note}
            </p>
          )}
        </nav>
      ) : (
        <button type="button" className="m-you-row" onClick={() => shell.go("settings")}>
          <Icon name="gear-six" size={18} />
          <span>{t("Settings")}</span>
          <Icon name="caret-right" size={16} />
        </button>
      )}
    </section>
  );
}
