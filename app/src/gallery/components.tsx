import { useState } from "react";
import type { Glow } from "../bindings/Glow";
import { artStyle } from "../brand/art";
import { BulkBar } from "../components/BulkBar";
import { Button } from "../components/Button";
import { Cover } from "../components/Cover";
import { Dialog } from "../components/Dialog";
import { Input, Select } from "../components/Input";
import { KeyFigure } from "../components/KeyFigure";
import { SegmentedControl } from "../components/SegmentedControl";
import { SideSheet } from "../components/SideSheet";
import { Switch } from "../components/Switch";
import { Tabs } from "../components/Tabs";
import { ToastView } from "../components/Toast";
import { useToast } from "../components/toast-context";
import { Row, Stage } from "./parts";
import type { GallerySection } from "./types";

const COLORS: Array<[string, string]> = [
  ["bg", "#0b0a12"], ["surface", "#15131f"], ["panel", "#100e1a"], ["sheet", "#0e0c16"], ["hairline", "#1a1826"], ["divider", "#221f31"],
  ["control-ring", "#2a2640"], ["strong-ring", "#3a3650"], ["text", "#eeeaf7"], ["text-2", "#c9c4da"], ["text-3", "#a59fbc"], ["text-4", "#a09ab8"],
  ["amber", "#ffb347"], ["amber-light", "#ffd08c"], ["highlight", "#fff1d6"], ["ember", "#e0602a"], ["violet", "#c3aeff"], ["violet-deep", "#8f6bff"],
  ["teal", "#7fd4c4"], ["pink", "#e7a6d8"], ["coral", "#e38fa0"], ["blue", "#8fb3ff"], ["lilac", "#b98ad8"],
];

const TYPE_SCALE: Array<[string, string, string]> = [
  ["t-rewind-hours", "Rewind hours", "812"],
  ["t-year-hours", "Year card hours", "1,204"],
  ["t-live-clock", "Live clock", "02:41:07"],
  ["t-rewind-h2", "Rewind chapter H2", "The month you vanished"],
  ["t-month-title", "Month chapter title", "A long October"],
  ["t-hero-game", "Hero game name", "Hollow Knight"],
  ["t-page-h1", "Page H1", "Plan"],
  ["t-section-h2", "Section H2", "Queue"],
  ["t-lead", "Year lead sentence", "You played most on Sundays, mostly after ten."],
  ["t-key-figure", "Chart key figure", "128 h"],
  ["t-row-title", "Card / row title", "Celeste"],
  ["t-body", "Body", "Moth keeps the timer running while you play."],
  ["t-label", "Label", "Hours per week"],
  ["t-meta", "Meta", "12 sessions - 3 h 40 m"],
  ["t-wordmark", "Wordmark", "moth"],
];

const SHADOWS: Array<[string, string]> = [["shadow-md", "var(--shadow-md)"], ["shadow-lg", "var(--shadow-lg)"], ["shadow-dialog", "var(--shadow-dialog)"], ["shadow-sheet", "var(--shadow-sheet)"]];
const RADII: Array<[string, string]> = [["chip 5", "var(--radius-chip)"], ["cover 8", "var(--radius-cover)"], ["control 10", "var(--radius-control)"], ["segment 12", "var(--radius-segment)"], ["nav/dialog 14", "var(--radius-nav)"], ["panel 20", "var(--radius-panel)"], ["year card 22", "var(--radius-year-card)"]];
const Z: Array<[string, number]> = [["header", 40], ["bulk bar", 60], ["sheet", 71], ["rewind", 85], ["onboarding", 88], ["dialogs", 90], ["toast", 95], ["ignite flash", 116], ["splash", 140]];

function Tokens() {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 32 }}>
      <Row label="colour">
        {COLORS.map(([n, c]) => (
          <div key={n} style={{ width: 92 }}>
            <div style={{ height: 40, borderRadius: 8, background: c, boxShadow: "inset 0 0 0 1px #2a2640" }} />
            <div className="t-meta">{n}</div>
            <div className="t-meta" style={{ color: "var(--c-text-3)" }}>{c}</div>
          </div>
        ))}
      </Row>
      <Row label="gradients">
        {["--grad-ember", "--grad-wing", "--grad-foil", "--grad-avatar", "--grad-support"].map((g) => (
          <div key={g} style={{ width: 180 }}>
            <div style={{ height: 24, borderRadius: 6, background: `var(${g})` }} />
            <div className="t-meta">{g.slice(2)}</div>
          </div>
        ))}
      </Row>
      <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
        {TYPE_SCALE.map(([cls, name, sample]) => (
          <div key={cls} style={{ display: "grid", gridTemplateColumns: "160px minmax(0,1fr)", gap: 16, alignItems: "baseline" }}>
            <span className="t-meta" style={{ color: "var(--c-text-3)" }}>{name}</span>
            <span className={cls} style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{sample}</span>
          </div>
        ))}
      </div>
      <Row label="radii">
        {RADII.map(([n, r]) => (
          <div key={n} style={{ width: 96 }}>
            <div style={{ height: 48, borderRadius: r, background: "var(--c-surface)", boxShadow: "inset 0 0 0 1px #3a3650" }} />
            <div className="t-meta">{n}</div>
          </div>
        ))}
      </Row>
      <Row label="shadows" gap={28}>
        {SHADOWS.map(([n, s]) => (
          <div key={n} style={{ width: 120 }}>
            <div style={{ height: 56, borderRadius: 10, background: "var(--c-surface)", boxShadow: s }} />
            <div className="t-meta">{n}</div>
          </div>
        ))}
      </Row>
      <Row label="z-layers">
        {Z.map(([n, z]) => (
          <span key={n} className="t-meta">{n} {z}</span>
        ))}
      </Row>
      <Row label="flare (idle, live)" gap={24}>
        <span className="flare" />
        <span className="flare flare-live" />
      </Row>
    </div>
  );
}

function Buttons() {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 20 }}>
      <Row label="primary / secondary / ghost">
        <Button variant="primary">Start session</Button>
        <Button variant="secondary">Mark finished</Button>
        <Button variant="ghost">Cancel</Button>
      </Row>
      <Row label="with icon">
        <Button variant="primary" icon="play" iconFill>Play</Button>
        <Button variant="secondary" icon="plus">Add a game</Button>
        <Button variant="ghost" icon="bell">Remind me</Button>
      </Row>
      <Row label="small (bulk bar) and extra small">
        <Button variant="primary" size="sm">Add to Up next</Button>
        <Button variant="secondary" size="sm">Set aside</Button>
        <Button variant="ghost" size="sm">Undo</Button>
      </Row>
      <Row label="icon (40, 32, 28)">
        <Button variant="ghost" iconOnly icon="gear" aria-label="Settings" />
        <Button variant="ghost" iconOnly icon="magnifying-glass" size="sm" aria-label="Search" />
        <Button variant="ghost" iconOnly icon="x" size="xs" aria-label="Dismiss" />
        <Button variant="secondary" iconOnly icon="bell" aria-label="Notifications" />
      </Row>
      <Row label="disabled">
        <Button variant="primary" disabled>Start session</Button>
        <Button variant="secondary" disabled>Mark finished</Button>
        <Button variant="ghost" disabled>Cancel</Button>
      </Row>
      <Row label="icons: regular and fill">
        <span style={{ display: "inline-flex", gap: 14, fontSize: 22 }}>
          <i className="ph ph-heart" aria-hidden="true" />
          <i className="ph-fill ph-heart" aria-hidden="true" style={{ color: "var(--c-pink)" }} />
          <i className="ph ph-moon-stars" aria-hidden="true" />
          <i className="ph ph-books" aria-hidden="true" />
          <i className="ph ph-chart-line-up" aria-hidden="true" />
          <i className="ph-fill ph-flag" aria-hidden="true" style={{ color: "var(--c-coral)" }} />
        </span>
      </Row>
    </div>
  );
}

function Controls() {
  const [seg, setSeg] = useState("year");
  const [seg2, setSeg2] = useState("grid");
  const [nav, setNav] = useState("tonight");
  const [yr, setYr] = useState("overview");
  const [sheet, setSheet] = useState("overview");
  const [name, setName] = useState("Hollow Knight");
  const [on, setOn] = useState(true);
  const [off, setOff] = useState(false);
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 24 }}>
      <Row label="segmented control">
        <SegmentedControl label="Period" value={seg} onChange={setSeg} options={[{ value: "year", label: "This year" }, { value: "month", label: "This month" }]} />
        <SegmentedControl label="View" value={seg2} onChange={setSeg2} options={[{ value: "grid", label: "Grid", icon: "squares-four" }, { value: "list", label: "List", icon: "list" }]} />
      </Row>
      <Row label="tabs: nav bar">
        <Tabs label="Main" value={nav} onChange={setNav} items={[{ id: "tonight", label: "Plan", icon: "moon-stars" }, { id: "library", label: "Library", icon: "books" }, { id: "year", label: "Stats", icon: "chart-line-up" }]} />
      </Row>
      <Row label="tabs: year sections (strong ring)">
        <Tabs label="Stats sections" value={yr} onChange={setYr} items={["overview", "sessions", "time", "games", "collection", "platforms", "taste"].map((id) => ({ id, label: id[0]!.toUpperCase() + id.slice(1) }))} />
      </Row>
      <div style={{ maxWidth: 460 }}>
        <Row label="tabs: sheet">
          <div style={{ width: "100%" }}>
            <Tabs variant="sheet" label="Game sections" value={sheet} onChange={setSheet} items={[{ id: "overview", label: "Overview" }, { id: "sessions", label: "Sessions" }, { id: "achievements", label: "Achievements" }, { id: "details", label: "Details" }]} />
          </div>
        </Row>
      </div>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit,minmax(240px,1fr))", gap: 20, maxWidth: 820 }}>
        <Input label="Game name" value={name} onChange={(e) => setName(e.target.value)} />
        <Input label="Hours" placeholder="0" hint="Whole or half hours." />
        <Input label="Disabled" value="Locked" disabled readOnly />
        <Select label="Shelf" defaultValue="none" options={[{ value: "none", label: "No shelf" }, { value: "co-op", label: "Co-op" }, { value: "short", label: "Short ones" }]} />
        <Select label="Disabled" disabled options={[{ value: "a", label: "Unavailable" }]} />
      </div>
      <Row label="switch (on, off, disabled)" gap={20}>
        <Switch label="Weekly progress and streaks" checked={on} onChange={setOn} />
        <Switch label="Reduce motion" checked={off} onChange={setOff} />
        <Switch label="Telemetry" checked={false} onChange={() => undefined} disabled />
      </Row>
    </div>
  );
}

function Overlays() {
  const [dialog, setDialog] = useState(false);
  const [sheet, setSheet] = useState(false);
  const [bulk, setBulk] = useState(3);
  const [log, setLog] = useState("nothing undone yet");
  const toast = useToast();
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 24 }}>
      <Row label="dialog and side sheet (Esc closes, focus is trapped)">
        <Button variant="secondary" onClick={() => setDialog(true)}>Open dialog</Button>
        <Button variant="secondary" onClick={() => setSheet(true)}>Open side sheet</Button>
      </Row>
      {dialog && (
        <Dialog
          title="Fix total hours"
          onClose={() => setDialog(false)}
          actions={
            <>
              <Button variant="ghost" onClick={() => setDialog(false)}>Cancel</Button>
              <Button variant="primary" onClick={() => setDialog(false)}>Save</Button>
            </>
          }
        >
          <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
            <span>Moth adds the difference as untracked play, so your sessions stay as they were.</span>
            <Input label="Total hours" defaultValue="42.5" />
          </div>
        </Dialog>
      )}
      {sheet && (
        <SideSheet label="Hollow Knight" onClose={() => setSheet(false)}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
            <h2 className="t-section-h2">Hollow Knight</h2>
            <Button variant="ghost" iconOnly icon="x" aria-label="Close" onClick={() => setSheet(false)} />
          </div>
          <Cover name="Hollow Knight" appid="367520" width={140} />
          <span style={{ color: "var(--c-text-3)" }}>The sheet slides in from the right over a dimmed page.</span>
        </SideSheet>
      )}
      <Row label="toast (live, through useToast)">
        <Button variant="secondary" onClick={() => toast("Hollow Knight set aside.")}>Toast</Button>
        <Button variant="secondary" onClick={() => toast("Moved to Up next.", { undo: () => setLog("undone at " + new Date().toLocaleTimeString()) })}>Toast with Undo</Button>
        <span className="t-meta" style={{ color: "var(--c-text-3)" }}>{log}</span>
      </Row>
      <Row label="toast (static: message, undo, dismiss)">
        <div style={{ width: "100%" }}>
          <Stage height={120}>
            <ToastView message="Moved to Up next." onUndo={() => undefined} onDismiss={() => undefined} />
          </Stage>
        </div>
      </Row>
      <Row label="bulk bar">
        <div style={{ width: "100%" }}>
          <Stage height={120}>
            <BulkBar count={bulk} onClear={() => setBulk(bulk + 1)}>
              <Button variant="primary" size="sm">Add to Up next</Button>
              <Button variant="secondary" size="sm">Mark finished</Button>
              <Button variant="secondary" size="sm">Set aside</Button>
              <select className="input" aria-label="Add to list" defaultValue="">
                <option value="">Add to shelf...</option>
                <option>Co-op</option>
              </select>
            </BulkBar>
          </Stage>
        </div>
      </Row>
    </div>
  );
}

export const glowAt = (p: number): Glow => ({ pull: p, moths: [], brightness: 0.62 + 0.46 * p, saturate: 0.5 + 0.6 * p, ring: p >= 0.6 ? "strong" : p >= 0.3 ? "soft" : "none", pool: p >= 0.35 ? p : 0 });

function placeholderNames(): string[] {
  const wanted = new Set([0, 1, 2, 3]);
  const out: string[] = [];
  for (let i = 0; wanted.size > 0 && i < 200; i++) {
    const name = ["Hollow Knight", "Celeste", "Outer Wilds", "Disco Elysium", "Stardew Valley", "Hades", "Dead Cells", "Tunic"][i] ?? "Game " + i;
    const s = artStyle(name);
    if (wanted.delete(s)) out.push(name);
  }
  return out;
}

function Covers() {
  const lit = [0.1, 0.35, 0.65, 1];
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 28 }}>
      <Row label="generated placeholders, the four styles (offline: no appid)" gap={20} align="flex-start">
        {placeholderNames().map((n) => (
          <div key={n} style={{ width: 132 }}>
            <Cover name={n} />
            <div className="t-meta" style={{ marginTop: 6 }}>{n} (style {artStyle(n)})</div>
          </div>
        ))}
      </Row>
      <Row label="steam cover over the placeholder (falls back when offline), and non-steam ids" gap={20} align="flex-start">
        <div style={{ width: 132 }}><Cover name="Hades" appid="1145360" /><div className="t-meta" style={{ marginTop: 6 }}>steam 1145360</div></div>
        <div style={{ width: 132 }}><Cover name="Some GOG Game" appid="gog:1207658924" /><div className="t-meta" style={{ marginTop: 6 }}>gog:</div></div>
        <div style={{ width: 132 }}><Cover name="Epic Thing" appid="epic:abc123" /><div className="t-meta" style={{ marginTop: 6 }}>epic:</div></div>
        <div style={{ width: 132 }}><Cover name="Genshin Impact" appid="local:genshin" /><div className="t-meta" style={{ marginTop: 6 }}>local:</div></div>
      </Row>
      <Row label="lit by play: pull 0.1 / 0.35 / 0.65 / 1, then the live game" gap={28} align="flex-start">
        {lit.map((p) => (
          <div key={p} style={{ width: 132 }}>
            <Cover name="Hollow Knight" appid="367520" glow={glowAt(p)} hoverLift />
            <div className="t-meta" style={{ marginTop: 6 }}>pull {p}</div>
          </div>
        ))}
        <div style={{ width: 132 }}>
          <Cover name="Hollow Knight" appid="367520" live glow={glowAt(1)} hoverLift />
          <div className="t-meta" style={{ marginTop: 6 }}>live</div>
        </div>
      </Row>
      <Row label="key figure" gap={32}>
        <KeyFigure value="128" label="hours played" color="var(--c-violet)" />
        <KeyFigure value="12" label="games finished" color="var(--c-teal)" />
        <KeyFigure value="7" label="took longer than guessed" color="var(--c-pink)" />
      </Row>
    </div>
  );
}

export const componentSections: GallerySection[] = [
  { id: "tokens", title: "Tokens", render: () => <Tokens /> },
  { id: "buttons", title: "Buttons and icons", render: () => <Buttons /> },
  { id: "controls", title: "Segmented, tabs, inputs, switch", render: () => <Controls /> },
  { id: "overlays", title: "Dialog, side sheet, toast, bulk bar", render: () => <Overlays /> },
  { id: "covers", title: "Covers and key figures", render: () => <Covers /> },
];
