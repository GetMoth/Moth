import { Button } from "../components/Button";
import { Icon } from "../components/Icon";
import { Tabs } from "../components/Tabs";
import { AvatarMenu } from "./AvatarMenu";
import { useShell } from "./context";
import { InboxBell } from "./Inbox";
import type { Layout } from "./layout";
import { LivePill } from "./LivePill";
import { LogoMark } from "./LogoMark";
import { nav, type NavScreen, type Screen } from "./screens";
import { useLiveLoad } from "./liveState";
import { usePhone } from "./usePhonePlatform";
import { useNow } from "./useNow";
import { t } from "../i18n/t";

const phoneTitle = (): Partial<Record<Screen, string>> => ({ tonight: t("Tonight"), library: t("Library"), year: t("Year"), settings: t("Settings"), you: t("You") });

export type HeaderProps = { layout: Layout; onSupport: () => void; onPublicPage: () => void; onTogglePause?: () => void };

function paletteHint(): string {
  return typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘K" : "Ctrl K";
}

export function LiveSlot({ wide, showPause, onOpen, onTogglePause }: { wide: boolean; showPause: boolean; onOpen: () => void; onTogglePause?: () => void }) {
  const load = useLiveLoad();
  const live = load.kind === "ready" ? load.status.live : null;
  const now = useNow(!!live && !live.paused);
  if (load.kind !== "ready" || !live) return null;
  const seconds = live.played_secs + (live.paused ? 0 : Math.max(0, now - load.fetchedAt) / 1000);
  return <LivePill name={live.name} appid={live.appid} seconds={seconds} paused={live.paused} wide={wide} showPause={showPause} onOpen={onOpen} onTogglePause={onTogglePause} />;
}

export function Header({ layout, onSupport, onPublicPage, onTogglePause }: HeaderProps) {
  const shell = useShell();
  const phone = usePhone(layout);
  const go = (s: Screen) => shell.go(s);
  const load = useLiveLoad();
  const pillOn = shell.screen !== "tonight" && load.kind === "ready" && !!load.status.live;

  return (
    <header className="m-hdr">
      <button type="button" className="m-hdr-logo" aria-label={t("Moth, go to Tonight")} onClick={() => go("tonight")}>
        <LogoMark />
        {layout.wordmark && !layout.mobile && <span className="t-wordmark">moth</span>}
      </button>
      {phone && <span className="m-hdr-title" aria-hidden="true">{phoneTitle()[shell.screen] ?? ""}</span>}
      {!layout.mobile && (
        <div className="m-hdr-nav">
          <Tabs<NavScreen> label={t("Main")} items={nav()} value={shell.screen as NavScreen} onChange={go} />
        </div>
      )}
      <div className="m-hdr-spacer" />
      {pillOn && <LiveSlot wide={layout.pillWide} showPause={!layout.mobile} onOpen={() => go("tonight")} onTogglePause={onTogglePause} />}
      {layout.mobile && shell.screen === "tonight" && (
        <button type="button" className="m-hdr-search" aria-label={t("Search and commands")} onClick={shell.palette.show}>
          <Icon name="magnifying-glass" size={18} />
        </button>
      )}
      {!layout.mobile && (
        <>
          <InboxBell />
          {layout.search && <Button variant="ghost" aria-label={t("Search and commands")} onClick={shell.palette.show} style={{ height: 36, minWidth: 36, gap: 8 }}>
            <Icon name="magnifying-glass" size={16} />
            {layout.desk && (
              <>
                <span>{t("Search")}</span>
                <kbd className="m-kbd" aria-hidden="true">{paletteHint()}</kbd>
              </>
            )}
          </Button>}
          {layout.gear && <Button variant="ghost" iconOnly icon="gear-six" aria-label={t("Settings")} className="m-gear" data-current={shell.screen === "settings"} onClick={() => go("settings")} />}
        </>
      )}
      {layout.mobile && <InboxBell showCount />}
      <AvatarMenu mobile={layout.mobile} headerHasSearch={layout.search && layout.gear} onSupport={onSupport} onPublicPage={onPublicPage} />
    </header>
  );
}
