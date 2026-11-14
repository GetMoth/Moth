import { useMemo, useState, type ReactNode } from "react";
import { ApiContext, type MothApi } from "../api";
import { unavailableApi } from "../api/unavailable";
import { Cover } from "../components/Cover";
import { AvatarMenuPanel } from "../shell/AvatarMenu";
import { PaletteView } from "../shell/CommandPalette";
import { DisplayProvider } from "../shell/DisplayProvider";
import { InboxPanel } from "../shell/Inbox";
import { LiveProvider } from "../shell/LiveProvider";
import { Shell } from "../shell/Shell";
import { ShellProvider } from "../shell/ShellProvider";
import { Splash } from "../shell/Splash";
import type { Command, InboxItem } from "../shell/context";
import type { Screen } from "../shell/screens";
import { Row } from "./parts";
import type { GallerySection } from "./types";

const liveApi: MothApi = {
  ...unavailableApi,
  platform: "gallery",
  getLiveStatus: () =>
    Promise.resolve({
      alive: true,
      open_sessions: [{ appid: "1030300", name: "Hollow Knight: Silksong", start: "" }],
      live: { appid: "1030300", name: "Hollow Knight: Silksong", start: "", source: "detected", paused: false, played_secs: 10125 },
      elsewhere: null, detection_paused_until: null,
    }),
};

function Frame({ width, children, label }: { width: number | string; children: ReactNode; label: string }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 8, maxWidth: "100%" }}>
      <div className="t-meta" style={{ color: "var(--c-text-3)" }}>{label}</div>
      <div className="m-frame" style={{ width, maxWidth: "100%", height: 340, overflow: "auto", transform: "translateZ(0)", borderRadius: 14, boxShadow: "inset 0 0 0 1px var(--c-hairline)", background: "var(--c-bg)" }}>
        {children}
      </div>
    </div>
  );
}

function ShellFrame({ width, screen, tv = false }: { width: number; screen: Screen; tv?: boolean }) {
  return (
    <ApiContext.Provider value={liveApi}>
      <DisplayProvider initialMode={tv ? "tv" : "desktop"} applyToDocument={false}>
        <ShellProvider initialScreen={screen} captureKeys={false}>
          <LiveProvider>
            <Shell showSplash={false} layoutWidth={tv ? undefined : width} />
          </LiveProvider>
        </ShellProvider>
      </DisplayProvider>
    </ApiContext.Provider>
  );
}

const SAMPLE_COMMANDS: Command[] = [
  { id: "pause", label: "Pause Silksong", sub: "Live session", icon: "pause", run: () => {} },
  { id: "stop", label: "Stop and save", sub: "Live session", icon: "stop", run: () => {} },
  { id: "log", label: "Log a session", sub: "Add time Moth didn't see", icon: "plus", run: () => {} },
  { id: "rewind", label: "Play your Rewind", sub: "Your 2026 so far", icon: "play", run: () => {} },
  { id: "game", label: "Hollow Knight: Silksong", sub: "Playing · ~18.7h left", leading: <Cover name="Hollow Knight: Silksong" width={24} />, hint: "Open", run: () => {} },
  { id: "tonight", label: "Go to Tonight", icon: "moon-stars", run: () => {} },
];

const SAMPLE_INBOX: InboxItem[] = [
  { id: "a", kind: "Untracked play", icon: "clock-countdown", tone: "var(--c-amber)", title: "Hades has 1.2h Moth didn't see on Saturday.", leading: <Cover name="Hades" width={30} />, actions: [{ id: "log", label: "Log it", icon: "check", primary: true, run: () => {} }, { id: "no", label: "Dismiss", icon: "x", run: () => {} }] },
  { id: "b", kind: "Out now", icon: "sparkle", tone: "var(--c-violet)", title: "Hades II is out.", leading: <Cover name="Hades II" width={30} />, actions: [{ id: "add", label: "Add to Library", icon: "plus", run: () => {} }] },
  { id: "c", kind: "Almost done", icon: "flag-checkered", tone: "var(--c-teal)", title: "Pentiment is about 40 minutes from the credits.", leading: <Cover name="Pentiment" width={30} />, actions: [{ id: "q", label: "Add to Up next", icon: "queue", run: () => {} }] },
];

function PaletteDemo() {
  const [index, setIndex] = useState(0);
  const [query, setQuery] = useState("");
  const items = useMemo(() => SAMPLE_COMMANDS.filter((c) => c.label.toLowerCase().includes(query.toLowerCase())), [query]);
  return (
    <div className="m-static" style={{ maxWidth: 600 }}>
      <PaletteView inline query={query} onQuery={(q) => { setQuery(q); setIndex(0); }} items={items} index={Math.min(index, Math.max(0, items.length - 1))} onHover={setIndex} onPick={() => {}} />
    </div>
  );
}

function SplashDemo() {
  const [run, setRun] = useState(0);
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
      <Row>
        <button type="button" className="btn btn-secondary" onClick={() => setRun((n) => n + 1)}>Replay splash</button>
        <span>Reduced motion (0.9s / 1.5s) follows the page switch above</span>
      </Row>
      <div style={{ position: "relative", height: 380, transform: "translateZ(0)", overflow: "hidden", borderRadius: 14, boxShadow: "inset 0 0 0 1px var(--c-hairline)" }}>
        {run > 0 && <Splash key={run} onDone={() => setRun(0)} />}
      </div>
    </div>
  );
}

export const shellSections: GallerySection[] = [
  {
    id: "shell-header",
    title: "Shell: header at four widths",
    render: () => (
      <div style={{ display: "flex", flexDirection: "column", gap: 24 }}>
        <Frame width={1280} label="1280px desktop. Wordmark, Search + shortcut, live pill with name and a clock (shown off Tonight).">
          <ShellFrame width={1280} screen="library" />
        </Frame>
        <Frame width={800} label="800px tablet with the live pill. Icon-only wordmark.">
          <ShellFrame width={800} screen="year" />
        </Frame>
        <Frame width={720} label="720px with the live pill: nothing fits beyond the nav, so the pill has no name, and Search and Settings leave the header (Ctrl K and the avatar menu keep them).">
          <ShellFrame width={720} screen="library" />
        </Frame>
        <Frame width={390} label="390px phone. Logo, bell, avatar; bottom tabs. The avatar menu also holds Search.">
          <ShellFrame width={390} screen="tonight" />
        </Frame>
      </div>
    ),
  },
  {
    id: "shell-palette",
    title: "Shell: command palette",
    render: () => <PaletteDemo />,
  },
  {
    id: "shell-inbox",
    title: "Shell: Needs-you inbox and avatar menu",
    render: () => (
      <div className="m-static" style={{ display: "flex", flexWrap: "wrap", gap: 24, alignItems: "flex-start" }}>
        <div style={{ width: 380 }}><InboxPanel items={[]} /></div>
        <div style={{ width: 380 }}><InboxPanel items={SAMPLE_INBOX} /></div>
        <div style={{ width: 240 }}>
          <AvatarMenuPanel label="Your profile" who="Mira" sub="@mira.plays" items={[{ id: "year", label: "Your year", icon: "chart-line-up", color: "#c3aeff", run: () => {} }, { id: "public_page", label: "Public page", icon: "globe-simple", color: "#c3aeff", run: () => {} }, { id: "settings", label: "Settings", icon: "gear-six", color: "#c3aeff", run: () => {} }, { id: "support", label: "Support Moth", icon: "heart", color: "#e7a6d8", run: () => {} }]} />
        </div>
        <div style={{ width: 240 }}>
          <AvatarMenuPanel label="Your profile" who="You" sub="Your backlog stays on this device" items={[{ id: "year", label: "Your year", icon: "chart-line-up", color: "#c3aeff", run: () => {} }, { id: "settings", label: "Settings", icon: "gear-six", color: "#c3aeff", run: () => {} }, { id: "support", label: "Support Moth", icon: "heart", color: "#e7a6d8", run: () => {} }]} />
        </div>
      </div>
    ),
  },
  {
    id: "shell-splash",
    title: "Shell: splash",
    render: () => <SplashDemo />,
  },
  {
    id: "shell-tv",
    title: "Shell: TV mode",
    render: () => (
      <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div className="t-meta" style={{ color: "var(--c-text-3)" }}>Click inside the frame, then use the arrow keys: focus jumps to the nearest control with a 3px ring. The frame is zoomed 1.25x as TV mode does.</div>
        <div style={{ zoom: 1.25, maxWidth: 960, height: 420, overflow: "auto", transform: "translateZ(0)", borderRadius: 14, boxShadow: "inset 0 0 0 1px var(--c-hairline)" }}>
          <ShellFrame width={960} screen="library" tv />
        </div>
      </div>
    ),
  },
];
