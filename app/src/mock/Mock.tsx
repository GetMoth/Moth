import { Button } from "../components/Button";
import { coverImage } from "../components/coverImage";
import { Icon } from "../components/Icon";
import { Section } from "../screens/settings/Section";
import "./mock.css";

/** Dev-only mocks for Nenad's review: `/mock?page=import&state=report|empty|error|help` and `/mock?page=calendar`. Not wired into the app. */
const q = new URLSearchParams(location.search);
const page = q.get("page") ?? "import";
const state = q.get("state") ?? "report";

function Cv({ name, appid }: { name: string; appid?: string }) {
  if (!appid) return <span className="mk-cv" data-none="">{name.slice(0, 2).toUpperCase()}</span>;
  return <span className="mk-cv" style={{ backgroundImage: coverImage(name, appid) }} />;
}

const MAYBE: Array<{ pn: string; pnSub: string; moth: string; mothSub: string; appid: string; done?: "merged" | "kept" }> = [
  { pn: "Hollow Knight Silksong", pnSub: "Playnite · 31h · Playing", moth: "Hollow Knight: Silksong", mothSub: "Steam · 28.7h", appid: "1030300" },
  { pn: "Baldurs Gate 3", pnSub: "Playnite · 64h · Playing", moth: "Baldur's Gate 3", mothSub: "Steam · 61.2h", appid: "1086940", done: "merged" },
  { pn: "Witcher 3 GOTY", pnSub: "Playnite · 120h · Completed", moth: "The Witcher 3: Wild Hunt", mothSub: "GOG · 118h", appid: "292030" },
  { pn: "Hades", pnSub: "Playnite · Epic · 22h", moth: "Hades II", mothSub: "Wishlist", appid: "1145350", done: "kept" },
];

const SKIPPED: Array<[string, string]> = [
  ["Steam", "A launcher, not a game"],
  ["Untitled entry 3", "No name in the file"],
  ["Hollow Knight", "Listed twice in the file; read once"],
  ["DirectX Runtime", "A tool, not a game"],
  ["Emulator: RetroArch", "An emulator, not a game"],
];

function Report() {
  return (
    <div className="mk-col">
      <div>
        <div className="mk-file">
          <Icon name="file-arrow-down" />
          <span>
            <b>games_export.json</b> · 1,284 games read · just now
          </span>
        </div>
      </div>
      <div className="mk-stats" role="status" aria-label="Import summary">
        <div className="mk-stat"><b>212</b><span>Added as new games</span></div>
        <div className="mk-stat"><b>948</b><span>Merged with games you had</span></div>
        <div className="mk-stat"><b>31</b><span>Skipped, see below</span></div>
        <div className="mk-stat"><b>86</b><span>Games that kept your store's hours</span></div>
        <Button variant="secondary" icon="arrow-counter-clockwise">Undo import</Button>
      </div>
      <p className="mk-sub">Moth only adds. Nothing you already had changed: where Steam, GOG or Epic already count a game's time, Moth kept theirs. Undo removes everything this import added.</p>

      <div className="mk-block">
        <div className="mk-block-head">
          <h3>Maybe the same game</h3>
          <span className="mk-count">12 to decide</span>
          <span className="mk-acts">
            <Button variant="secondary">Merge all</Button>
            <Button variant="ghost">Keep all separate</Button>
          </span>
        </div>
        <p className="mk-sub">These names are close to games already in Moth. Merge if they are the same game. Anything you leave is imported as its own game, so nothing is lost.</p>
        {MAYBE.map((m) => (
          <div key={m.pn} className="mk-pair">
            <span className="mk-side">
              <Cv name={m.pn} />
              <span className="mk-names"><b>{m.pn}</b><span>{m.pnSub}</span></span>
            </span>
            <span className="mk-arrow" aria-hidden="true"><Icon name="arrow-right" /></span>
            <span className="mk-side">
              <Cv name={m.moth} appid={m.appid} />
              <span className="mk-names"><b>{m.moth}</b><span>{m.mothSub}</span></span>
            </span>
            {m.done === "merged" ? (
              <span className="mk-done">Merged<button type="button">Undo</button></span>
            ) : m.done === "kept" ? (
              <span className="mk-done">Kept separate · won't ask again</span>
            ) : (
              <span className="mk-acts">
                <Button variant="primary" size="sm">Merge</Button>
                <Button variant="secondary" size="sm">Keep separate</Button>
              </span>
            )}
          </div>
        ))}
        <span className="mk-more">8 more to decide</span>
      </div>

      <div className="mk-block">
        <div className="mk-block-head">
          <h3>Skipped</h3>
          <span className="mk-count">31</span>
        </div>
        {SKIPPED.map(([name, why]) => (
          <div key={name} className="mk-skip"><b>{name}</b><span>{why}</span></div>
        ))}
        <span className="mk-more">and 26 more</span>
      </div>
    </div>
  );
}

function Empty() {
  return (
    <div className="mk-col">
      <div className="mk-state">
        <h3>Nothing new in this export</h3>
        <p>All 1,284 games in games_export.json are already in Moth. Hours and statuses were left as they are.</p>
        <span className="mk-acts"><Button variant="secondary">Done</Button></span>
      </div>
    </div>
  );
}

function ErrorState() {
  return (
    <div className="mk-col">
      <div className="mk-state" data-tone="bad">
        <h3>This isn't a Playnite export</h3>
        <p>Moth couldn't find a list of games in library_backup.zip. Export your library from Playnite as JSON, then pick that file.</p>
        <span className="mk-acts">
          <Button variant="primary" icon="folder-open">Pick another file</Button>
          <Button variant="ghost" icon="question">How to export from Playnite</Button>
        </span>
      </div>
    </div>
  );
}

function Help() {
  return (
    <div className="mk-col" style={{ maxWidth: 560 }}>
      <div className="mk-state">
        <h3>Export your library from Playnite</h3>
        <span className="mk-placeholder">Steps are placeholders until a real Playnite export is tried</span>
        <ol className="mk-steps">
          <li>In Playnite, open Add-ons and install a JSON library export add-on.</li>
          <li>Run it from the Extensions menu. It writes <code>games_export.json</code> into Playnite's folder.</li>
          <li>Back in Moth, choose Import, then Playnite export, and pick that file.</li>
        </ol>
        <p>Moth reads each game's name, play time and status. Tags and categories stay in Playnite.</p>
        <span className="mk-acts"><Button variant="primary">Pick the file</Button><Button variant="ghost">Close</Button></span>
      </div>
    </div>
  );
}

const MONTHS: Array<{ month: string; count: string; rows: Array<{ appid: string; name: string; day: number; mon: string; when: string; dlc?: string; alert?: boolean }> }> = [
  { month: "September 2026", count: "2", rows: [
    { appid: "1145350", name: "Hades II", day: 25, mon: "Sep", when: "Out yesterday" },
    { appid: "1030300", name: "Sea of Sorrow", day: 29, mon: "Sep", when: "In 3 days", dlc: "Hollow Knight: Silksong", alert: true },
  ] },
  { month: "October 2026", count: "3", rows: [
    { appid: "2868840", name: "Slay the Spire 2", day: 14, mon: "Oct", when: "In 18 days", alert: true },
    { appid: "1086940", name: "Shadows of the Underdark", day: 21, mon: "Oct", when: "In 25 days", dlc: "Baldur's Gate 3" },
    { appid: "1627720", name: "Lies of P: Overture", day: 30, mon: "Oct", when: "In 34 days", dlc: "Lies of P" },
  ] },
  { month: "Later in 2026", count: "1", rows: [{ appid: "1245620", name: "Elden Ring Nightreign", day: 4, mon: "Dec", when: "In 69 days" }] },
  { month: "No date yet", count: "2", rows: [
    { appid: "1091500", name: "Cyberpunk 2", day: 0, mon: "TBA", when: "Date not announced" },
    { appid: "1809540", name: "Nine Sols: Yi's Story", day: 0, mon: "TBA", when: "Date not announced", dlc: "Nine Sols" },
  ] },
];

function Calendar() {
  return (
    <div className="mk-col mk-cal">
      <div className="mk-filter">
        <Button variant="secondary" aria-pressed>All 8</Button>
        <Button variant="ghost">Wishlist 4</Button>
        <Button variant="ghost">DLC 4</Button>
      </div>
      {MONTHS.map((m) => (
        <div key={m.month} className="mk-month tn-radar">
          <h3>{m.month}<span>{m.count}</span></h3>
          <div className="tn-radar-list">
            {m.rows.map((r) => (
              <div key={r.name} className="tn-radar-row">
                <button type="button" className="tn-radar-cover" aria-label={r.name}><span style={{ backgroundImage: coverImage(r.dlc ?? r.name, r.appid) }} /></button>
                <span className="tn-radar-date">
                  <span className="tn-radar-day">{r.day || "–"}</span>
                  <span className="tn-radar-mon">{r.mon}</span>
                </span>
                <div className="tn-radar-text">
                  <span className="tn-radar-name">{r.name}{r.dlc && <span className="mk-tag">DLC</span>}</span>
                  {r.dlc && <span className="tn-radar-dlc">DLC for {r.dlc}</span>}
                  <span className="tn-radar-when">{r.when}</span>
                </div>
                <Button variant="ghost" className="tn-radar-act" aria-pressed={r.dlc ? undefined : !!r.alert}>
                  <Icon name={r.dlc ? "arrow-right" : r.alert ? "bell-ringing" : "bell"} size={16} />
                  {r.dlc ? "Open game" : r.alert ? "Alert on" : "Alert me"}
                </Button>
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}


const W3 = "292030";
const WEEKS: Array<[string, number, boolean?]> = [["5 Oct", 0.55], ["12 Oct", 0.8], ["19 Oct", 0.35], ["26 Oct", 0.95], ["2 Nov", 0.7], ["9 Nov", 0.6], ["This week", 0.45, true]];

function GoalCovers() {
  return (
    <span className="mk-goal-covers" aria-hidden="true">
      <span style={{ backgroundImage: coverImage("The Witcher 3: Wild Hunt", W3) }} />
      <span style={{ backgroundImage: coverImage("The Witcher 3: Wild Hunt", W3), filter: "hue-rotate(160deg) saturate(1.2)" }} />
    </span>
  );
}

function Goal({ late }: { late: boolean }) {
  const target = 0.62;
  return (
    <section className="tn-section pn mk-goal" aria-label="Finish before a release">
      <div className="pn-head"><h2 className="pn-title">Beat it before it's out</h2></div>
      <div className="mk-goal-head">
        <GoalCovers />
        <span className="mk-goal-title">
          <b>The Witcher 3: Wild Hunt, once more</b>
          <span>before <b style={{ color: "var(--c-text)" }}>Songs of the Path</b> <span className="mk-tag">DLC</span> · out 18 Mar 2027</span>
        </span>
        <Button variant="primary" icon="play">Play now</Button>
      </div>
      <div className="mk-goal-big">
        <div><b>{late ? "61" : "143"}<small>days</small></b><span>until it's out</span></div>
        <div><b>{late ? "38" : "44"}<small>h</small></b><span>to go of 52h · main story</span></div>
        <div data-key=""><b>{late ? "4.4" : "2.2"}<small>h/week</small></b><span>{late ? "about 38 min a day" : "about 19 min a day"}</span></div>
      </div>
      <div className="mk-race">
        <div className="mk-race-track">
          <span className="mk-race-done" style={{ width: late ? "27%" : "15%" }} />
          <span className="mk-race-pace" style={{ left: late ? "112%" : `${target * 100}%`, display: late ? "none" : undefined }} title="At your pace" />
          <span className="mk-race-out" aria-hidden="true"><Icon name="flag-checkered" size={14} /></span>
        </div>
        <div className="mk-race-legend">
          <span><b>8h</b> played this run · since 2 Oct</span>
          <span>{late ? "at your pace: 9 Apr" : "at your pace: 21 Jan"}</span>
          <span>out <b>18 Mar</b></span>
        </div>
      </div>
      {late ? (
        <p className="mk-goal-say" data-tone="late"><b>3 weeks late</b> at your pace of 2.1h a week. Play <b>4.4h a week</b> from now to finish on 18 Mar, or pick a shorter run: main story only is already set.</p>
      ) : (
        <p className="mk-goal-say" data-tone="good"><b>On track, 8 weeks early.</b> You've played this run 3.1h a week; you need <b>2.2h</b>. A free weekend would put you a month ahead.</p>
      )}
      <div>
        <div className="mk-weeks">
          {WEEKS.map(([w, f, now]) => (
            <div key={w}><i data-now={now || undefined} style={{ height: `${Math.round((late ? f * 0.6 : f) * 100)}%` }} /><u style={{ bottom: late ? "88%" : "44%" }} /></div>
          ))}
        </div>
        <div className="mk-weeks-lbl">{WEEKS.map(([w]) => <span key={w}>{w}</span>)}</div>
        <p className="mk-sub">Each week of this run. The dashed line is the {late ? "4.4h" : "2.2h"} a week you need.</p>
      </div>
      <div className="mk-goal-acts">
        <Button variant="secondary" icon="list-plus">Put it first in Up next</Button>
        <Button variant="ghost" icon="sliders-horizontal">Change goal</Button>
        <span className="mk-spacer" />
        <Button variant="ghost">Stop this goal</Button>
      </div>
    </section>
  );
}

function GoalSetup() {
  return (
    <section className="tn-section pn mk-goal" aria-label="Finish before a release">
      <div className="pn-head"><h2 className="pn-title">Beat it before it's out</h2></div>
      <div className="mk-setup">
        <div className="mk-setup-row">
          <span>Coming up</span>
          <div className="mk-pick"><span className="mk-cv" style={{ backgroundImage: coverImage("The Witcher 3: Wild Hunt", W3), filter: "hue-rotate(160deg)" }} />Songs of the Path <span className="mk-tag">DLC</span><em>18 Mar 2027</em><Icon name="caret-down" /></div>
        </div>
        <div className="mk-setup-row">
          <span>Game to beat</span>
          <div className="mk-pick"><span className="mk-cv" style={{ backgroundImage: coverImage("The Witcher 3: Wild Hunt", W3) }} />The Witcher 3: Wild Hunt<em>DLC's game</em><Icon name="caret-down" /></div>
        </div>
        <div className="mk-setup-row">
          <span>How</span>
          <div className="mk-seg">
            <Button variant="secondary" aria-pressed>A new run</Button>
            <Button variant="secondary">Finish my run</Button>
          </div>
        </div>
        <div className="mk-setup-row">
          <span>How far</span>
          <div className="mk-seg">
            <Button variant="secondary" aria-pressed>Main story · 52h</Button>
            <Button variant="secondary">Main + extras · 103h</Button>
            <Button variant="secondary">Everything · 173h</Button>
          </div>
        </div>
        <div className="mk-preview">You'd need <b>2.6h a week</b>, about 22 min a day, for <b>20 weeks</b>. You play Moth about 9h a week, so this fits beside your other games.</div>
        <div className="mk-goal-acts">
          <Button variant="primary">Set goal</Button>
          <Button variant="ghost">Cancel</Button>
        </div>
      </div>
    </section>
  );
}

const CHECKPOINTS: Array<[number, string, string, boolean?]> = [[0.2, "10h", "White Orchard", true], [0.4, "20h", "Velen", false], [0.6, "31h", "Novigrad", false], [0.8, "42h", "Skellige", false]];
const MILESTONES: Array<{ icon: string; name: string; text: string; got?: boolean; m?: number }> = [
  { icon: "flag-banner", name: "Set out", text: "Goal set · 2 Oct", got: true },
  { icon: "fire", name: "4 weeks on pace", text: "Earned last Sunday", got: true },
  { icon: "mountains", name: "Halfway there", text: "13h to go", m: 0.48 },
  { icon: "moon-stars", name: "A long night", text: "Play 3h in one sitting", m: 0.7 },
  { icon: "lightning", name: "A month early", text: "Finish by 18 Feb", m: 0.55 },
  { icon: "trophy", name: "Beaten before it's out", text: "The last one", m: 0.24 },
];

function Hunt({ live }: { live: boolean }) {
  const p = 0.24;
  const p2 = 0.28;
  const C = 2 * Math.PI * 62;
  const week = 1.6 / 2.2;
  const week2 = 2.0 / 2.2;
  return (
    <section className="tn-section pn mk-goal hq" data-live={live || undefined} aria-label="Finish before a release" style={{ ["--p" as string]: `${p * 100}%`, ["--p2" as string]: `${(live ? p2 : p) * 100}%` }}>
      <div className="pn-head"><h2 className="pn-title">Beat it before it's out</h2></div>
      <div className="hq-top">
        <div className="mk-goal-head" style={{ gridTemplateColumns: "auto minmax(0, 1fr)" }}>
          <GoalCovers />
          <span className="mk-goal-title">
            <b>The Witcher 3: Wild Hunt, once more</b>
            <span>before <b style={{ color: "var(--c-text)" }}>Songs of the Path</b> <span className="mk-tag">DLC</span> · main story, 52h</span>
          </span>
        </div>
        <span className="hq-count"><b>143</b>days left</span>
      </div>
      <div className="hq-quest">
        <div className="hq-track">
          <span className="hq-fill" />
          <span className="hq-head" />
          {CHECKPOINTS.map(([at, h, name, got]) => (
            <span key={h} className="hq-cp" data-got={got || undefined} style={{ left: `${at * 100}%` }}>
              <Icon name={got ? "check" : "lock-simple"} size={14} />
              <span className="hq-cp-t">{name}</span>
              <span className="hq-cp-l">{h}</span>
            </span>
          ))}
          <span className="hq-cp" data-end="" style={{ left: "100%" }}>
            <Icon name="flag-checkered" size={16} />
            <span className="hq-cp-t">Out 18 Mar</span>
            <span className="hq-cp-l">52h</span>
          </span>
          {live && <span className="hq-float">+2.1h tonight</span>}
        </div>
      </div>
      <div className="hq-row">
        <div className="hq-ring" style={{ ["--o1" as string]: `${C * (1 - week)}`, ["--o2" as string]: `${C * (1 - (live ? week2 : week))}` }}>
          <svg viewBox="0 0 150 150" aria-hidden="true">
            <circle className="bg" cx="75" cy="75" r="62" />
            <circle className="fg" cx="75" cy="75" r="62" strokeDasharray={C} strokeDashoffset={C * (1 - (live ? week2 : week))} />
          </svg>
          <span className="hq-ring-c"><b>{live ? "2.0" : "1.6"}</b><span>of 2.2h this week</span></span>
        </div>
        <div className="hq-ms">
          {MILESTONES.map((m) => (
            <div key={m.name} className="hq-m" data-got={m.got || undefined}>
              <Icon name={m.icon} fill={m.got} />
              <span><b>{m.name}</b><span>{m.text}</span>{!m.got && <small style={{ ["--m" as string]: `${(m.m ?? 0) * 100}%` }} />}</span>
            </div>
          ))}
        </div>
      </div>
      <p className="hq-say"><b>On track, 8 weeks early.</b> You need <b>2.2h a week</b>, about 19 min a day; you're playing 3.1h. Weeks on pace<span className="hq-streak">{[1, 1, 1, 1, 0, 1, 1].map((on, i) => <i key={i} data-on={on || undefined} />)}</span></p>
      <div className="mk-goal-acts">
        <Button variant="primary" icon="play">{live ? "Playing now" : "Play now"}</Button>
        <Button variant="secondary" icon="list-plus">Put it first in Up next</Button>
        <span className="mk-spacer" />
        <Button variant="ghost" icon="sliders-horizontal">Change goal</Button>
        <Button variant="ghost">Stop</Button>
      </div>
    </section>
  );
}

const OTHER_GOALS: Array<{ name: string; appid: string; run: string; before: string; when: string; p: number; tone: "good" | "late"; say: string; pace: string }> = [
  { name: "Cyberpunk 2077", appid: "1091500", run: "finish my run", before: "Night Shift", when: "31 Jan · 83 days", p: 0.71, tone: "late", say: "2 weeks late", pace: "3.4h a week" },
  { name: "Hollow Knight", appid: "367520", run: "a new run", before: "Ash Garden", when: "no date yet", p: 0.38, tone: "good", say: "No date to race", pace: "your own pace" },
];

function Mid({ live }: { live: boolean }) {
  const p = 12 / 52;
  const p2 = 14.1 / 52;
  return (
    <section className="tn-section pn mk-goal hq" data-live={live || undefined} aria-label="Finish before a release" style={{ ["--p" as string]: `${p * 100}%`, ["--p2" as string]: `${(live ? p2 : p) * 100}%` }}>
      <div className="pn-head"><h2 className="pn-title">Beat it before it's out</h2><span className="mk-spacer" /><span className="hq-n">3 goals</span></div>
      <div className="hq-top">
        <div className="mk-goal-head" style={{ gridTemplateColumns: "auto minmax(0, 1fr)" }}>
          <GoalCovers />
          <span className="mk-goal-title">
            <b>The Witcher 3: Wild Hunt, once more</b>
            <span>before <b style={{ color: "var(--c-text)" }}>Songs of the Path</b> <span className="mk-tag">DLC</span> · main story, 52h</span>
          </span>
        </div>
        <span className="hq-count"><b>143</b>days left</span>
      </div>
      <div className="hq-quest">
        <div className="hq-track">
          <span className="hq-fill" />
          <span className="hq-head" />
          {[[0.25, "13h"], [0.5, "26h"], [0.75, "39h"]].map(([at, h]) => (
            <span key={h as string} className="hq-cp" data-got={(at as number) <= p || undefined} style={{ left: `${(at as number) * 100}%` }}>
              <Icon name={(at as number) <= p ? "check" : "lock-simple"} size={14} />
              <span className="hq-cp-l">{h}</span>
            </span>
          ))}
          <span className="hq-cp" data-end="" style={{ left: "100%" }}>
            <Icon name="flag-checkered" size={16} />
            <span className="hq-cp-t">Out 18 Mar</span>
            <span className="hq-cp-l">52h</span>
          </span>
          {live && <span className="hq-float">+2.1h tonight</span>}
        </div>
      </div>
      <div className="mk-goal-big hq-stats">
        <div><b>{live ? "37.9" : "40"}<small>h</small></b><span>to go of 52h</span></div>
        <div data-key=""><b>2.0<small>h/week</small></b><span>you need · about 17 min a day</span></div>
        <div><b>{live ? "4.7" : "4.0"}<small>h/week</small></b><span>your pace · since 4 Oct</span></div>
        <div><b>{live ? "27 Dec" : "3 Jan"}</b><span>you'd finish at your pace</span></div>
        <div><b>{live ? "14.1" : "12"}<small>h</small></b><span>played this run · {live ? "8" : "7"} sessions</span></div>
        <div><b>{live ? "3.7" : "1.6"}<small>/ 2.0h</small></b><span>this week</span></div>
      </div>
      <div>
        <div className="mk-weeks" style={{ gridTemplateColumns: "repeat(4, minmax(0, 1fr))" }}>
          {WEEKS.slice(3).map(([w, f, now]) => (
            <div key={w}><i data-now={now || undefined} style={{ height: `${Math.round((now && live ? 0.92 : f) * 100)}%` }} /><u style={{ bottom: "50%" }} /></div>
          ))}
        </div>
        <div className="mk-weeks-lbl" style={{ gridTemplateColumns: "repeat(4, minmax(0, 1fr))" }}>{WEEKS.slice(3).map(([w]) => <span key={w}>{w}</span>)}</div>
      </div>
      <p className="hq-say"><b>On track, {live ? "11" : "10"} weeks early.</b> The dashed line is the 2.0h a week you need. A free weekend would cut a month off.</p>
      <div className="mk-goal-acts">
        <Button variant="primary" icon="play">{live ? "Playing now" : "Play now"}</Button>
        <Button variant="secondary" icon="list-plus">Put it first in Up next</Button>
        <span className="mk-spacer" />
        <Button variant="ghost" icon="sliders-horizontal">Change goal</Button>
        <Button variant="ghost">Stop</Button>
      </div>
      <div className="hq-others">
        <div className="hq-others-h"><span>Your other goals</span><Button variant="ghost" icon="plus">New goal</Button></div>
        {OTHER_GOALS.map((g) => (
          <button key={g.name} type="button" className="hq-o">
            <span className="mk-cv" style={{ backgroundImage: coverImage(g.name, g.appid) }} />
            <span className="hq-o-t"><b>{g.name}, {g.run}</b><span>before {g.before} · {g.when}</span></span>
            <span className="hq-o-bar" style={{ ["--p" as string]: `${g.p * 100}%` }}><i /></span>
            <span className="hq-o-s" data-tone={g.tone}><b>{g.say}</b><span>{g.pace}</span></span>
          </button>
        ))}
      </div>
    </section>
  );
}


const LANGS: Array<[string, string, string]> = [
  ["en", "English", "English"], ["de", "Deutsch", "German"], ["fr", "Français", "French"], ["es", "Español", "Spanish"], ["pt", "Português (Brasil)", "Portuguese"], ["it", "Italiano", "Italian"], ["nl", "Nederlands", "Dutch"], ["pl", "Polski", "Polish"], ["cs", "Čeština", "Czech"], ["sv", "Svenska", "Swedish"], ["nb", "Norsk", "Norwegian"], ["da", "Dansk", "Danish"], ["fi", "Suomi", "Finnish"], ["tr", "Türkçe", "Turkish"], ["hu", "Magyar", "Hungarian"], ["ru", "Русский", "Russian"], ["uk", "Українська", "Ukrainian"], ["sr", "Srpski", "Serbian"], ["ja", "日本語", "Japanese"], ["ko", "한국어", "Korean"], ["zh", "简体中文", "Chinese"], ["ar", "العربية", "Arabic"], ["he", "עברית", "Hebrew"], ["id", "Bahasa Indonesia", "Indonesian"], ["vi", "Tiếng Việt", "Vietnamese"], ["lv", "Latviešu", "Latvian"], ["et", "Eesti", "Estonian"],
];

function LangRowA() {
  return (
    <Section head={{ id: "display", title: "Display" }}>
      <div className="st-row" data-kind="select">
        <span className="st-row-text">
          <span className="st-row-label">Language</span>
          <span className="st-row-sub">Menus, dates and numbers. Game names stay as the stores spell them.</span>
        </span>
        <select className="input mk-lang-select" defaultValue="auto" aria-label="Language">
          <option value="auto">Same as this device (English)</option>
          {LANGS.map(([code, native]) => (
            <option key={code} value={code}>{native}</option>
          ))}
        </select>
      </div>
      <div className="st-row">
        <span className="st-row-text">
          <span className="st-row-label">Text size</span>
          <span className="st-row-sub">Everything scales together.</span>
        </span>
        <div className="seg"><label className="seg-opt"><input type="radio" name="ts" defaultChecked /><span>Normal</span></label><label className="seg-opt"><input type="radio" name="ts" /><span>Large</span></label></div>
      </div>
    </Section>
  );
}

function LangRowB() {
  return (
    <div className="mk-lang-b">
      <Section head={{ id: "display", title: "Display" }}>
        <button type="button" className="st-row mk-lang-row">
          <span className="st-row-text">
            <span className="st-row-label">Language</span>
            <span className="st-row-sub">Menus, dates and numbers. Game names stay as the stores spell them.</span>
          </span>
          <span className="mk-lang-now">Same as this device · English <Icon name="caret-right" /></span>
        </button>
      </Section>
      <div className="mk-lang-sheet" role="dialog" aria-label="Language">
        <div className="mk-lang-sheet-head">
          <h2>Language</h2>
          <input className="input" placeholder="Search" aria-label="Search languages" />
        </div>
        <ul className="mk-lang-list">
          <li data-on="true"><span><b>Same as this device</b><small>English</small></span><Icon name="check" /></li>
          {LANGS.map(([code, native, english]) => (
            <li key={code} dir={code === "ar" || code === "he" ? "rtl" : undefined}><span><b>{native}</b>{native !== english && <small>{english}</small>}</span></li>
          ))}
        </ul>
        <p className="mk-note">Moth restarts in the new language. Translations are drafts; a native speaker reviews each before release.</p>
      </div>
    </div>
  );
}


type KeyState = "empty" | "added" | "error" | "held" | "android" | "android-empty";

const THEMES: [string, string, boolean][] = [["night", "Night", false], ["void", "Void", false], ["arctic", "Arctic", false], ["sweetheart", "Sweetheart", true], ["christmas", "Christmas", true], ["coffee", "Coffee", true], ["paper", "Paper", true], ["cassette", "Cassette", true], ["polar", "Polar", true], ["crt", "CRT", true], ["reef", "Reef", true]];

function KeyCards({ android, held }: { android: boolean; held: boolean }) {
  const shown = THEMES.filter(([, , paid]) => !(android && paid && !held));
  return (
    <div className="st-row" data-kind="cards">
      <span className="st-row-text">
        <span className="st-row-label">Theme</span>
        <span className="st-row-sub">Changes the colours of the whole app. Every colour keeps its meaning.</span>
      </span>
      <div className="st-cards">
        {shown.map(([v, name, paid]) => {
          const locked = paid && !held;
          return (
            <label key={v} className="st-card" data-card={v} data-licence={locked ? "locked" : paid ? "owned" : undefined}>
              <input type="radio" name="mk-theme" defaultChecked={v === "night"} disabled={locked} />
              <span className="st-card-prev" aria-hidden="true"><span className="st-card-pan"><span className="st-card-line" /><span className="st-card-bars"><i /><i /><i /><i /></span></span><span className="st-card-btn" /></span>
              <span className="st-card-name">{v === "night" && <Icon name="check" size={16} />}{locked && <Icon name="lock-simple" size={16} />}{name}</span>
              {locked && <span className="st-card-status">Locked</span>}
            </label>
          );
        })}
      </div>
    </div>
  );
}

function KeyRow({ state }: { state: KeyState }) {
  const held = state === "held" || state === "added" || state === "android";
  return (
    <div className="st-row mk-key" data-kind="key">
      <span className="st-row-text">
        <span className="st-row-label">Theme key</span>
        <span className="st-row-sub">Paste a key to add the themes it includes. Keys stay with your profile and reach your other devices when they sync.</span>
      </span>
      <div className="mk-key-body">
        <textarea className="input mk-key-field" aria-invalid={state === "error" || undefined} rows={3} spellCheck={false} placeholder="MOTH-LICENCE-1.…" defaultValue={state === "error" ? "MOTH-LICENSE-1.eyJraW5kIjoibWVtYmVyIiwiaG9sZGVyIjoiTWlyYSJ9" : ""} aria-label="Theme key" />
        <div className="mk-key-actions">
          <Button variant="secondary" icon="key">Add key</Button>
          {state === "added" && <span className="mk-key-msg" data-tone="ok"><Icon name="check-circle" size={16} />Key added. Your themes are unlocked.</span>}
          {state === "error" && <span className="mk-key-msg" data-tone="bad" role="alert"><Icon name="warning-circle" size={16} />That key is not a Moth key. Paste the whole text from the email.</span>}
        </div>
        {held && (
          <ul className="mk-key-list" aria-label="Your keys">
            <li><Icon name="key" size={16} /><span><b>Member</b> · Mira Kovač</span><small>Valid until 12 Mar 2027</small></li>
            {state !== "android" && <li><Icon name="key" size={16} /><span><b>Pack</b> · Mira Kovač</span><small>Yours for good</small></li>}
          </ul>
        )}
      </div>
    </div>
  );
}

function Keys({ state }: { state: KeyState }) {
  const android = state.startsWith("android");
  const held = state === "held" || state === "added" || state === "android";
  return (
    <Section head={{ id: "display", title: "Themes" }}>
      <KeyCards android={android} held={held} />
      <KeyRow state={state} />
      {!android && (
        <div className="st-row">
          <span className="st-row-text">
            <span className="st-row-label">Support Moth</span>
            <span className="st-row-sub">Moth is free. Supporters get the extra themes as a thank-you.</span>
          </span>
          <Button variant="ghost" icon="arrow-square-out">Open the supporter page</Button>
        </div>
      )}
    </Section>
  );
}

export default function Mock() {
  if (page === "keys") {
    const st = (["empty", "added", "error", "held", "android", "android-empty"].includes(state) ? state : "empty") as KeyState;
    const what: Record<KeyState, string> = { empty: "Desktop · no key yet: paid themes show locked", added: "Desktop · right after a key was added", error: "Desktop · the pasted text is not a key", held: "Desktop · holding a membership and a pack", android: "Android · with a key: its themes appear, no supporter row", "android-empty": "Android · no key: only the free themes, nothing locked, no supporter row" };
    return (
      <div className="mk">
        <h1 className="mk-title">Theme key · {what[st]}</h1>
        <div className="mk-col">
          <Keys state={st} />
        </div>
      </div>
    );
  }
  if (page === "language")
    return (
      <div className="mk">
        <h1 className="mk-title">{state === "b" ? "B · a row that opens the full list" : "A · a dropdown in Settings › Display"}</h1>
        <p className="mk-note">Native names, so anyone can find their own language. "Same as this device" follows the system language and is the default.</p>
        {state === "b" ? <LangRowB /> : <LangRowA />}
      </div>
    );
  if (page === "calendar")
    return (
      <div className="mk">
        <h1 className="mk-title">Coming up</h1>
        <p className="mk-note">Opened from the Release radar's "See all upcoming". Wishlisted games and DLC for games you own, by month.</p>
        <Calendar />
      </div>
    );
  if (page === "goal")
    return (
      <div className="mk">
        <div className="mk-col mk-tn">{state === "setup" ? <GoalSetup /> : state === "mid" || state === "mid-live" ? <Mid live={state === "mid-live"} /> : state === "hunt" || state === "live" ? <Hunt live={state === "live"} /> : <Goal late={state === "late"} />}</div>
      </div>
    );
  const body = state === "empty" ? <Empty /> : state === "error" ? <ErrorState /> : state === "help" ? <Help /> : <Report />;
  return (
    <div className="mk">
      <Section head={{ id: "data", title: "Data", description: state === "help" ? undefined : "Import from Playnite" }}>{body}</Section>
    </div>
  );
}
