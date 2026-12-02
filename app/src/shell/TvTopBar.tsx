import { useEffect, useState } from "react";
import { Icon } from "../components/Icon";
import { PadGlyph } from "../pad/glyphs";
import { usePad } from "../pad/padContext";
import { clockLabel } from "./clockLabel";
import { useShell } from "./context";
import { LiveSlot } from "./Header";
import { InboxBell } from "./Inbox";
import { LogoMark } from "./LogoMark";
import { useLiveLoad } from "./liveState";
import { nav, type Screen } from "./screens";
import { t } from "../i18n/t";

function useClock(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 20_000);
    return () => clearInterval(t);
  }, []);
  return now;
}

/** The header in TV and controller mode: bigger targets, LB and RB glyphs beside the page tabs, the live pill on every page but Tonight. */
export function TvTopBar() {
  const shell = useShell();
  const { glyphs } = usePad();
  const load = useLiveLoad();
  const now = useClock();
  const pillOn = shell.screen !== "tonight" && load.kind === "ready" && !!load.status.live;

  return (
    <header className="tvbar">
      <div className="tvbar-side">
        <button type="button" className="tvbar-brand" aria-label={t("Go to Plan")} onClick={() => shell.go("tonight")}>
          <LogoMark size={40} />
          <span className="t-wordmark">moth</span>
        </button>
      </div>
      <nav className="tvbar-tabs" aria-label={t("Main navigation")}>
        <PadGlyph button="lb" set={glyphs} outline />
        {nav().map((n) => (
          <button key={n.id} type="button" className="tvbar-tab" aria-current={n.id === shell.screen ? "page" : undefined} onClick={() => shell.go(n.id as Exclude<Screen, "settings">)}>
            <Icon name={n.icon} />
            <span>{n.label}</span>
          </button>
        ))}
        <PadGlyph button="rb" set={glyphs} outline />
      </nav>
      <div className="tvbar-side tvbar-right">
        {pillOn && <LiveSlot wide showPause={false} onOpen={() => shell.go("tonight")} />}
        <span className="tvbar-clock">{clockLabel(now)}</span>
        <InboxBell showCount />
        <button type="button" className="tvbar-btn" aria-label={t("Search and commands")} onClick={shell.palette.show}>
          <Icon name="magnifying-glass" />
        </button>
        <button type="button" className="tvbar-btn m-gear" aria-label={t("Settings")} data-current={shell.screen === "settings"} onClick={() => shell.go("settings")}>
          <Icon name="gear-six" />
        </button>
      </div>
    </header>
  );
}
