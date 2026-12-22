import { PartBoundary } from "./ScreenBoundary";
import { RepairBanner } from "./RepairBanner";
import { UpdateBanner } from "./UpdateBanner";
import { memo, useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useApi } from "../api";
import { useToast } from "../components/toast-context";
import { BottomTabs } from "./BottomTabs";
import { LogStrip } from "./LogStrip";
import { useTextScale } from "./useTextScale";
import { useCommands, useShell, type Command } from "./context";
import { useDisplay } from "./display";
import { useLiveFlags } from "./liveState";
import { Header } from "./Header";
import { TvTopBar } from "./TvTopBar";
import { DisconnectOverlay } from "../pad/DisconnectOverlay";
import { PromptBar } from "../pad/PromptBar";
import { useUndoOnView } from "../pad/useUndoOnView";
import { layoutFor, type Layout } from "./layout";
import { GameSheet } from "../screens/card/GameSheet";
import { Rewind } from "../screens/rewind/Rewind";
import { useRewindNudges } from "../screens/rewind/useRewindNudges";
import { ComingBackHost } from "../screens/tonight/ComingBack";
import { OfflineBanner } from "../screens/tonight/PageHeader";
import { useOnline } from "../screens/tonight/useOnline";
import { Tonight } from "../screens/tonight/Tonight";
import { LayoutContext } from "./layoutContext";
import { useOverlays } from "./overlayContext";
import { useDataCopyInbox } from "./useDataCopyInbox";
import { useHltbInbox } from "./useHltbInbox";
import { useWatcherInbox } from "./useWatcherInbox";
import { useDeviceInbox } from "./useDeviceInbox";
import { useKeepShownTokens } from "./recentChangesState";
import { useReleaseMovedInbox } from "./useReleaseMovedInbox";
import { useUpdateInbox } from "./useUpdateInbox";
import { useConnectorInbox } from "./useConnectorInbox";
import { useTrackingToast } from "./useTrackingToast";
import { SyncCompatStrip } from "./SyncCompatStrip";
import { useLongSessionInbox } from "./useLongSessionInbox";
import { usePlacementInbox } from "./usePlacementInbox";
import { useRemotePlayInbox } from "./useRemotePlayInbox";
import { useChoiceInbox } from "./useChoiceInbox";
import { useUnmatchedInbox } from "./useUnmatchedInbox";
import { nav, screenTitle, type Screen } from "./screens";
import { useFirstRunGate } from "./firstRunGate";
import { Dialogs } from "../dialogs/Dialogs";
import { Deferred } from "./Deferred";
import { lazyNamed, preloadWhenIdle } from "./lazyLoad";
import { Library, Settings, Year, You } from "./screenParts";
import { Splash } from "./Splash";
import { shouldShowSplash } from "./splashTiming";
import { useRootWidth } from "./useRootWidth";
import { useSpatialNav } from "./useSpatialNav";
import { useUnderlay } from "./useUnderlay";
import { useCrashOffer, useProblemCapture } from "./problems";
import { useCloudSessionNotes, useLaunchFailures } from "./usePlayGame";
import { usePhoneUsage } from "./usePhoneUsage";
import { ScreenBoundary } from "./ScreenBoundary";
import "../styles/phone.css";
import { usePhonePlatform } from "./usePhonePlatform";
import { messageOf } from "../api/errors";
import { useUndoToast } from "./useUndoable";
import { t } from "../i18n/t";
import { ThemeFx } from "../fx/PackEffect";
import { useThemeSpec } from "../themes";

function useNavCommands() {
  const shell = useShell();
  const api = useApi();
  const toast = useToast();
  const { go, openDialog } = shell;
  const commands = useMemo<Command[]>(
    () => [
      ...nav().map((n) => ({ id: `go-${n.id}`, label: t("Go to {}", n.label), icon: n.icon, run: () => go(n.id) })),
      { id: "go-settings", label: t("Settings"), icon: "gear-six", run: () => go("settings") },
      { id: "send-report", label: t("Send a report"), icon: "paper-plane-tilt", keywords: ["problem", "crash", "issue", "feedback", "bug"], run: () => openDialog({ kind: "send-report" }) },
      { id: "request-feature", label: t("Request a feature"), icon: "lightbulb", keywords: ["idea", "suggest", "feedback"], run: () => void api.openFeatureRequest().catch((e: unknown) => toast(messageOf(e))) },
    ],
    [go, openDialog, api, toast],
  );
  useCommands("shell", commands);
}

function useDataNotices() {
  const api = useApi();
  const showUndo = useUndoToast();
  useEffect(
    () =>
      api.onDataChanged((change) => {
        for (const notice of change.notices ?? []) showUndo(notice.text, [notice.undo]);
      }),
    [api, showUndo],
  );
}

const CommandPalette = lazyNamed(() => import("./CommandPalette"), "CommandPalette");

/** A pack's sky across the top of every page (Polar's aurora). */
function Sky() {
  if (!useThemeSpec().sky) return null;
  return (
    <div className="m-sky" aria-hidden="true">
      <ThemeFx slot="sky" />
    </div>
  );
}

function ShellEffects() {
  useNavCommands();
  useDataNotices();
  usePlacementInbox();
  useUnmatchedInbox();
  useChoiceInbox();
  useRemotePlayInbox();
  useDataCopyInbox();
  useHltbInbox();
  useWatcherInbox();
  useReleaseMovedInbox();
  useConnectorInbox();
  useTrackingToast();
  useKeepShownTokens();
  useLongSessionInbox();
  useRewindNudges();
  useProblemCapture();
  useCrashOffer();
  useLaunchFailures();
  useCloudSessionNotes();
  usePhoneUsage();
  useUndoOnView();
  return null;
}

function InboxBanners() {
  const decisionSheet = useDeviceInbox();
  const syncStrip = useUpdateInbox();
  return (
    <>
      {syncStrip && <SyncCompatStrip strip={syncStrip} />}
      {decisionSheet}
    </>
  );
}

const ScreenView = memo(function ScreenView({ screen, onBack }: { screen: Screen; onBack: () => void }) {
  if (screen === "tonight") return <Tonight />;
  return (
    <Deferred fallback={<section className="m-page" aria-busy="true" />}>
      {screen === "you" ? <You onBack={onBack} /> : screen === "library" ? <Library /> : screen === "year" ? <Year /> : <Settings />}
    </Deferred>
  );
});

export type ShellProps = { children?: ReactNode; showSplash?: boolean; layoutWidth?: number };

export function Shell({ children, showSplash = true, layoutWidth }: ShellProps) {
  const shell = useShell();
  const toast = useToast();
  const api = useApi();
  const display = useDisplay();
  const online = useOnline();
  const root = useRef<HTMLDivElement>(null);
  const measured = useRootWidth(root);
  const { hasLive, paused } = useLiveFlags();
  const pill = shell.screen !== "tonight" && hasLive;
  const width = layoutWidth ?? measured;
  const layout: Layout = useMemo(() => layoutFor(width, pill), [width, pill]);
  const setupOpen = useFirstRunGate().active;
  const [announced, setAnnounced] = useState("");
  const titled = useRef(shell.screen);
  useEffect(() => {
    const name = screenTitle(shell.screen);
    document.title = `${name} · Moth`;
    if (titled.current !== shell.screen) setAnnounced(name);
    titled.current = shell.screen;
  }, [shell.screen]);
  useEffect(() => {
    root.current?.querySelectorAll(":scope > .m-hdr, :scope > .tvbar, :scope > .m-bottom-tabs, :scope > .m-log-strip").forEach((el) => el.toggleAttribute("inert", setupOpen));
  }, [setupOpen]);
  const [splash, setSplash] = useState(() => showSplash && shouldShowSplash());
  const endSplash = useCallback(() => setSplash(false), []);

  const cameFrom = useRef<Screen>("tonight");
  useEffect(() => {
    if (shell.screen !== "you" && shell.screen !== "settings") cameFrom.current = shell.screen;
  }, [shell.screen]);
  const phonePlatform = usePhonePlatform(layout.mobile);
  const phone = layout.mobile && !display.tv && phonePlatform;
  const textScale = useTextScale(phone);
  const underRewind = shell.rewindScope !== null;
  const sheetOpen = shell.game !== null;
  const stripShown = phone && !underRewind && !sheetOpen && shell.dialog === null && !shell.palette.open;
  useUnderlay(underRewind);
  useSpatialNav(root, display.tv);
  useEffect(() => preloadWhenIdle(), []);
  useEffect(() => {
    const root = document.documentElement;
    root.toggleAttribute("data-phone", phone);
    root.toggleAttribute("data-strip", stripShown);
    return () => {
      root.removeAttribute("data-phone");
      root.removeAttribute("data-strip");
    };
  }, [phone, stripShown]);

  const onTogglePause = useCallback(() => void (paused ? api.liveResume() : api.livePause()).catch((e: unknown) => toast(messageOf(e))), [paused, api, toast]);
  const { openSupport: onSupport, openPublicPage: onPublicPage } = useOverlays();
  const { go, openDialog } = shell;
  const onBack = useCallback(() => go(cameFrom.current), [go]);
  const onReport = useCallback(() => openDialog({ kind: "send-report" }), [openDialog]);

  return (
    <div ref={root} className="m-shell" data-tv={display.tv ? "1" : undefined} data-mobile={layout.mobile} data-phone={phone ? "1" : undefined} data-strip={stripShown ? "1" : undefined} data-sheet={sheetOpen ? "1" : undefined} data-under-rewind={underRewind ? "true" : undefined} style={{ "--main-max": layout.mainMax, "--main-pad": layout.mainPad, "--ts": textScale } as CSSProperties}>
      {splash && <Splash onDone={endSplash} />}
      <Sky />
      <div className="m-sr-only" aria-live="polite">{announced}</div>
      {display.tv ? <PartBoundary api={api} part="top bar" resetKey={shell.screen}><TvTopBar /></PartBoundary> : <PartBoundary api={api} part="header" resetKey={shell.screen}><Header layout={layout} onTogglePause={onTogglePause} onSupport={onSupport} onPublicPage={onPublicPage} /></PartBoundary>}
      <LayoutContext.Provider value={layout}>
        <main className="m-main" inert={underRewind || setupOpen}>
          <PartBoundary api={api} part="banners" resetKey={shell.screen}>
            {display.tv && !online && shell.screen !== "tonight" && <OfflineBanner />}
            {!phone && <RepairBanner />}
            <InboxBanners />
            <UpdateBanner ready={!splash && !setupOpen} />
          </PartBoundary>
          {children ?? (
            <ScreenBoundary api={api} screen={shell.screen} onReport={onReport}>
              <ScreenView screen={shell.screen} onBack={onBack} />
            </ScreenBoundary>
          )}
        </main>
      </LayoutContext.Provider>
      <PartBoundary api={api} part="banners" resetKey={shell.screen}>
        {phone && stripShown && <RepairBanner phone />}
      </PartBoundary>
      <PartBoundary api={api} part="log strip" resetKey={shell.screen}>
        {stripShown && <LogStrip />}
      </PartBoundary>
      <PartBoundary api={api} part="tabs" resetKey={shell.screen}>
        {layout.mobile && <BottomTabs screen={shell.screen} onGo={shell.go} />}
      </PartBoundary>
      <PartBoundary api={api} part="game sheet" onFail={shell.closeGame} resetKey={shell.game}>
        <GameSheet />
      </PartBoundary>
      <PartBoundary api={api} part="dialogs" onFail={shell.closeDialog} resetKey={shell.dialog}>
        <Dialogs />
      </PartBoundary>
      <PartBoundary api={api} part="coming back" resetKey={shell.screen}>
        <ComingBackHost />
      </PartBoundary>
      <DisconnectOverlay />
      <PartBoundary api={api} part="rewind" onFail={shell.closeRewind} resetKey={shell.rewindScope}>
        <Rewind onSupport={onSupport} />
      </PartBoundary>
      <PartBoundary api={api} part="prompt bar" resetKey={shell.screen}>
        <PromptBar />
      </PartBoundary>
      {shell.palette.open && (
        <PartBoundary api={api} part="command palette" onFail={shell.palette.hide}>
          <Deferred>
            <CommandPalette />
          </Deferred>
        </PartBoundary>
      )}
      <ShellEffects />
    </div>
  );
}
