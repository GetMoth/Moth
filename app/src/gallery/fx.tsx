import { useEffect, useState, type ReactNode } from "react";
import { art } from "../brand/art";
import { Button } from "../components/Button";
import { Cover } from "../components/Cover";
import { Select } from "../components/Input";
import { Switch } from "../components/Switch";
import { Aurora, CountUp, Flare, MarkSwarm, MothSwarm, RewindAtmosphere, REWIND_CHAPTERS, SparkBurst, YearCardFrame, useIgnite, useReducedMotion, yearWall } from "../fx";
import { BlurredBackdrop, FilmGrain, LightLayer } from "../fx/extras";
import { glowAt } from "./components";
import { Row, Stage } from "./parts";
import type { GallerySection } from "./types";

const NAMES = ["Hollow Knight", "Celeste", "Outer Wilds", "Disco Elysium", "Stardew Valley", "Hades", "Dead Cells", "Tunic", "Balatro", "Hades II"];
const COVERS = NAMES.map((n) => art(n));

function ReduceToggle() {
  const reduced = useReducedMotion();
  const [forced, setForced] = useState(false);
  useEffect(() => {
    const el = document.documentElement;
    if (forced) el.setAttribute("data-motion", "reduce");
    else el.removeAttribute("data-motion");
    return () => el.removeAttribute("data-motion");
  }, [forced]);
  return (
    <Row label="forces data-motion=reduce on html; the OS setting and Settings override are read the same way">
      <label style={{ display: "flex", alignItems: "center", gap: 10 }}>
        Force reduced motion <Switch label="Force reduced motion" checked={forced} onChange={setForced} />
      </label>
      <span className="t-meta">useReducedMotion() = {String(reduced)}</span>
    </Row>
  );
}

const hostBox = (w: number, h: number): React.CSSProperties => ({ width: w, height: h, borderRadius: 14, background: "var(--color-surface, #15131f)", boxShadow: "inset 0 0 0 1px var(--c-hairline)", position: "relative", isolation: "isolate" });

function Swarms() {
  const inst: Array<[string, number, number, number, number, number]> = [
    ["Live hero cover (Tonight): 44, 9, 1.6", 44, 9, 1.6, 150, 220],
    ["Live game tile (Library): 26, 9, 1.4", 26, 9, 1.4, 120, 180],
    ["Year avatar: 26, 7, 1", 26, 7, 1, 80, 80],
    ["Notification badge: 10, 7, .8", 10, 7, 0.8, 8, 8],
    ["Rewind #1 game: 40, 10, 1.4", 40, 10, 1.4, 130, 190],
    ["Rewind your type: 44, 12, 1.6", 44, 12, 1.6, 150, 90],
    ["Rewind share card: 40, 14, 1.5", 40, 14, 1.5, 190, 120],
  ];
  return (
    <>
      <ReduceToggle />
      <Row label="MothSwarm instances (pad, n, size). Not mounted at all under reduced motion." gap={64}>
        {inst.map(([label, pad, n, size, w, h]) => (
          <div key={label} style={{ padding: pad, display: "flex", flexDirection: "column", gap: 10 }}>
            <div style={hostBox(w, h)}>
              <MothSwarm pad={pad} n={n} size={size} behind />
            </div>
            <div className="t-meta" style={{ maxWidth: 190 }}>{label}</div>
          </div>
        ))}
      </Row>
    </>
  );
}

function Covers() {
  return (
    <>
      <Row label="lit by play, pull 0 / .2 / .35 / .5 / .65 / .85 / 1 (Rust glow(); moth tiers are computed but unused)" gap={28}>
        {[0, 0.2, 0.35, 0.5, 0.65, 0.85, 1].map((p) => (
          <div key={p} style={{ width: 132 }}>
            <Cover name="Hollow Knight" appid="367520" glow={glowAt(p)} hoverLift />
            <div className="t-meta" style={{ marginTop: 6 }}>pull {p}</div>
          </div>
        ))}
      </Row>
      <Row label="live: tile swarm, then hero swarm" gap={56}>
        <div style={{ width: 132, margin: 26 }}>
          <Cover name="Hades" live glow={glowAt(1)} />
        </div>
        <div style={{ width: 200, margin: 44 }}>
          <Cover name="Hollow Knight" live liveSwarm="hero" glow={glowAt(1)} />
        </div>
      </Row>
    </>
  );
}

function Marks() {
  return (
    <Row label="splash (gap 5.5, inset .06, 300px) / onboarding (gap 3.2) / Rewind (gap 3.4, inset .06). Click to relaunch." gap={32}>
      <div style={{ width: 300 }}><MarkSwarm gap={5.5} inset={0.06} /></div>
      <div style={{ width: 220 }}><MarkSwarm gap={3.2} /></div>
      <div style={{ width: 210 }}><MarkSwarm gap={3.4} inset={0.06} /></div>
    </Row>
  );
}

function Bursts() {
  const [burst, setBurst] = useState<{ id: number; n: number } | null>(null);
  const { flash, ignite } = useIgnite();
  const [lamp, setLamp] = useState(0);
  const fire = (n: number) => setBurst({ id: Date.now(), n });
  return (
    <>
      <ReduceToggle />
      <Row gap={12}>
        <Button variant="primary" onClick={() => fire(460)}>SparkBurst (chapter 1, 460)</Button>
        <Button onClick={() => fire(520)}>Celebrate (520)</Button>
        <Button onClick={() => { ignite(); setLamp((k) => k + 1); }}>Ignite flash + lampOn</Button>
      </Row>
      <Stage height={320}>
        {burst && <SparkBurst key={burst.id} n={burst.n} ox={0.5} oy={0.55} onDone={() => setBurst(null)} />}
        <div style={{ position: "absolute", left: "50%", top: "50%", width: 120, translate: "-50% -50%" }}>
          <Cover key={lamp} name="Hades" appid="1145360" ignite={lamp > 0} />
        </div>
      </Stage>
      {flash}
    </>
  );
}

function Counts() {
  const [k, setK] = useState(0);
  return (
    <Row gap={24}>
      <span className="t-rewind-hours" style={{ minWidth: 220 }}><CountUp to={812} dur={2200} replayKey={k} /></span>
      <Button onClick={() => setK((v) => v + 1)}>Replay</Button>
      <span className="t-meta">eases 1-(1-k)^3 over 2200ms, snaps to the final value at +150ms; under reduced motion it renders the final value at once</span>
    </Row>
  );
}

function Flares() {
  return (
    <Row gap={40}>
      <div style={{ display: "flex", alignItems: "center", gap: 10 }}><Flare /> idle</div>
      <div style={{ display: "flex", alignItems: "center", gap: 10 }}><Flare variant="live" label="Live" /> live pulse</div>
      <div style={{ display: "flex", alignItems: "center", gap: 10, padding: 14 }}><Flare variant="badge" label="3 new" /> badge with swarm</div>
    </Row>
  );
}

function YearCard() {
  return (
    <div style={{ maxWidth: 980 }}>
      <YearCardFrame wall={yearWall(COVERS)}>
        <div style={{ position: "relative", padding: "24px 32px 36px", minHeight: 240, display: "flex", flexDirection: "column", gap: 16 }}>
          <span className="t-meta">Your year card (Phase 8 supplies the content)</span>
          <div style={{ position: "relative", isolation: "isolate", width: 104, height: 104, transform: "scale(.8)", transformOrigin: "left center" }}>
            <MothSwarm pad={26} n={7} size={1} behind />
            <span style={{ position: "absolute", left: 8, top: 8, width: 88, height: 88, borderRadius: "50%", background: "linear-gradient(140deg,#ffd08c,#e7a6d8 50%,#c3aeff)" }} />
            <span className="t-live-clock" style={{ position: "absolute", left: 12, top: 12, width: 80, height: 80, borderRadius: "50%", display: "grid", placeItems: "center", background: "radial-gradient(circle at 35% 30%,#2a2340,#12101d)", boxShadow: "0 0 0 3px #100e1a", font: "600 30px var(--font-heading)", color: "#ffd08c" }}>M</span>
          </div>
          <span style={{ font: "600 96px/.85 var(--font-heading)", letterSpacing: "-.045em", background: "linear-gradient(180deg,#fff1d6,#ffd08c 45%,#ffb347)", WebkitBackgroundClip: "text", backgroundClip: "text", color: "transparent" }}>362h</span>
        </div>
      </YearCardFrame>
    </div>
  );
}

function Rewind() {
  const [chapter, setChapter] = useState(1);
  return (
    <>
      <ReduceToggle />
      <Select label="Chapter" value={String(chapter)} onChange={(e) => setChapter(Number(e.target.value))} options={Array.from({ length: REWIND_CHAPTERS }, (_, i) => ({ value: String(i + 1), label: `Chapter ${i + 1}` }))} />
      <Stage height={420}>
        <div style={{ position: "absolute", inset: 0, background: "#0b0a12", isolation: "isolate" }}>
          <RewindAtmosphere chapter={chapter} covers={COVERS} />
          <div style={{ position: "relative", display: "grid", placeItems: "center", height: "100%" }}>
            <span style={{ width: 160 }}><MarkSwarm gap={3.4} inset={0.06} /></span>
          </div>
        </div>
      </Stage>
      <Row label="Aurora orbs alone" gap={12}>
        <div style={{ position: "relative", width: 360, height: 180, background: "#0b0a12", isolation: "isolate", overflow: "hidden", borderRadius: 14 }}><Aurora /></div>
      </Row>
    </>
  );
}

function Unmounted() {
  const [grain, setGrain] = useState(false);
  const [bokeh, setBokeh] = useState(0);
  return (
    <>
      <Row label="Built but not mounted anywhere in the app (README 6.10). Mounted here only." gap={20}>
        <label style={{ display: "flex", alignItems: "center", gap: 10 }}>
          Film grain <Switch label="Film grain" checked={grain} onChange={setGrain} />
        </label>
        <Button variant="primary" onClick={() => setBokeh((k) => k + 1)}>Press for bokeh</Button>
      </Row>
      {grain && <FilmGrain />}
      <LightLayer fxKey={bokeh} />
      <Stage height={200}>
        <div style={{ position: "absolute", inset: 0, isolation: "isolate", background: "#0b0a12" }}>
          <BlurredBackdrop image={COVERS[1]!} />
        </div>
      </Stage>
    </>
  );
}

const wrap = (node: ReactNode) => () => node;

export const fxSections: GallerySection[] = [
  { id: "fx-swarm", title: "FX: MothSwarm", render: wrap(<Swarms />) },
  { id: "fx-covers", title: "FX: lit covers", render: wrap(<Covers />) },
  { id: "fx-mark", title: "FX: MarkSwarm", render: wrap(<Marks />) },
  { id: "fx-burst", title: "FX: SparkBurst and ignite", render: wrap(<Bursts />) },
  { id: "fx-count", title: "FX: CountUp", render: wrap(<Counts />) },
  { id: "fx-flare", title: "FX: Flare", render: wrap(<Flares />) },
  { id: "fx-year", title: "FX: year card frame", render: wrap(<YearCard />) },
  { id: "fx-rewind", title: "FX: Rewind atmosphere", render: wrap(<Rewind />) },
  { id: "fx-unmounted", title: "FX: grain, bokeh, backdrop", render: wrap(<Unmounted />) },
];
