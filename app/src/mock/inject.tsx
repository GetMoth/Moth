import { createRoot } from "react-dom/client";
import { Button } from "../components/Button";
import { Icon } from "../components/Icon";

const mode = document.documentElement.dataset.mock ?? "";

export function GoalRow() {
  return (
    <div className="mkg">
      <span className="cd-row-l">Goal</span>
      <div className="mkg-body">
        <div className="mkg-top">
          <span className="mkg-what"><b>Finish my run</b> by <b>3 Oct</b></span>
          <Button variant="ghost" icon="sliders-horizontal">Change</Button>
          <Button variant="ghost">Clear</Button>
        </div>
        <div className="mkg-bar" style={{ ["--p" as string]: "21%" }}>
          <span className="mkg-fill" />
          {[0.25, 0.5, 0.75].map((at) => <u key={at} style={{ left: `${at * 100}%` }} />)}
          <span className="mkg-end"><Icon name="flag-checkered" size={14} /></span>
        </div>
        <div className="mkg-nums">
          <span><b>7</b> days left</span>
          <span><b>11.8h</b> to go</span>
          <span data-key=""><b>11.8h</b> this week to make it</span>
        </div>
        <a className="mkg-open" href="#tonight">Open in Tonight's goals <Icon name="arrow-right" size={14} /></a>
      </div>
    </div>
  );
}

export function SetGoalRow({ open }: { open: boolean }) {
  if (!open)
    return (
      <div className="mkg">
        <span className="cd-row-l">Goal</span>
        <div className="mkg-body">
          <div className="mkg-top">
            <Button variant="secondary" icon="flag-banner">Set a goal</Button>
            <span className="mkg-hint">Beat it by a date, or before something comes out</span>
          </div>
        </div>
      </div>
    );
  return (
    <div className="mkg">
      <span className="cd-row-l">Goal</span>
      <div className="mkg-body mkg-set">
        <div className="mkg-seg"><span>By</span><div className="cd-slots"><button type="button" aria-pressed="false">A date</button><button type="button" aria-pressed="true">Before a release</button></div></div>
        <div className="mkg-pick"><span className="mkg-cv" style={{ backgroundImage: "linear-gradient(135deg, #5a3a2a, #1c1410)" }} />Pentiment: The Last Page <span className="mk-tag">DLC</span><em>5 Dec</em><Icon name="caret-down" size={14} /></div>
        <div className="mkg-seg"><span>How</span><div className="cd-slots"><button type="button" aria-pressed="true">Finish my run</button><button type="button" aria-pressed="false">A new run</button></div></div>
        <div className="mkg-seg"><span>How far</span><div className="cd-slots"><button type="button" aria-pressed="true">Main · 15h</button><button type="button" aria-pressed="false">+ extras · 18h</button><button type="button" aria-pressed="false">All · 24h</button></div></div>
        <p className="mkg-hint">You'd need <b>1.2h a week</b> for 10 weeks. It also shows on Tonight.</p>
        <div className="mkg-top"><Button variant="primary">Set goal</Button><Button variant="ghost">Cancel</Button></div>
      </div>
    </div>
  );
}

function rowLabel(el: Element) {
  return el.querySelector(":scope > .cd-row-l")?.textContent?.trim();
}

function mount(host: Element, node: React.ReactNode, before: Element | null) {
  const div = document.createElement("div");
  div.dataset.mkg = "";
  host.insertBefore(div, before);
  createRoot(div).render(node);
}

function card() {
  const plan = document.querySelector(".cd-plan");
  if (!plan || plan.querySelector("[data-mkg]")) return;
  const rows = Array.from(plan.querySelectorAll(":scope > .cd-row, :scope > .cd-rl-row"));
  const finish = rows.filter((r) => rowLabel(r) === "Finish by" || (r.classList.contains("cd-rl-row") && rowLabel(r) === ""));
  const anchor = finish[0]?.nextElementSibling ?? null;
  for (const r of finish) (r as HTMLElement).style.display = "none";
  if (mode === "goal-card") mount(plan, <GoalRow />, anchor);
  else {
    mount(plan, <SetGoalRow open={mode === "goal-card-set"} />, anchor);
    for (const el of Array.from(plan.querySelectorAll(".cd-late, .cd-plan-head [data-tone]"))) (el as HTMLElement).style.display = "none";
  }
}

function radar() {
  for (const row of Array.from(document.querySelectorAll(".tn-radar-row"))) {
    if (row.querySelector("[data-mkg]")) continue;
    const act = row.querySelector(".tn-radar-act");
    mount(row, <Button variant="ghost" icon="flag-banner" className="tn-radar-act">Set a goal</Button>, act);
  }
  const first = Array.from(document.querySelectorAll(".tn-q-row")).find((r) => r.querySelector(".tn-q-name")?.textContent?.includes("Pentiment"))?.querySelector(".tn-q-slot");
  if (first && !first.querySelector("[data-mkg]")) mount(first, <span className="mkg-flag"><Icon name="flag-checkered" size={12} />Goal · 7 days</span>, null);
}

const tick = () => (mode.startsWith("goal-card") ? card() : radar());
new MutationObserver(tick).observe(document.body, { childList: true, subtree: true });
tick();
