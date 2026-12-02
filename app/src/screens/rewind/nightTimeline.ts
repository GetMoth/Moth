import type { NightSession } from "../../bindings/NightSession";

export type NightBar = { session: NightSession; x: number; w: number; lane: number };
export type NightTick = { x: number; label: string };
export type NightTrack = { bars: NightBar[]; ticks: NightTick[]; lanes: number };

const DAY = 1440;

const minutes = (hhmm: string): number | null => {
  const m = /^(\d{1,2}):(\d{2})$/.exec(hhmm.trim());
  return m ? Number(m[1]) * 60 + Number(m[2]) : null;
};

const clock = (total: number) => {
  const t = ((total % DAY) + DAY) % DAY;
  return `${String(Math.floor(t / 60)).padStart(2, "0")}:00`;
};

/**
 * Lays a night's sessions on one track. The sessions arrive in the order they began; a clock that falls back
 * (23:10 then 01:52) means midnight passed. Sessions that overlap take separate lanes.
 */
export function nightTrack(sessions: NightSession[]): NightTrack {
  const spans: { session: NightSession; a: number; b: number }[] = [];
  let prev = -Infinity;
  for (const session of sessions) {
    const s = minutes(session.start);
    const e = minutes(session.end);
    if (s === null || e === null) continue;
    let a = s;
    while (a < prev) a += DAY;
    let b = e;
    while (b < a) b += DAY;
    spans.push({ session, a, b });
    prev = a;
  }
  if (!spans.length) return { bars: [], ticks: [], lanes: 1 };
  const t0 = Math.min(...spans.map((s) => s.a));
  const t1 = Math.max(...spans.map((s) => s.b), t0 + 1);
  const total = t1 - t0;
  const laneEnds: number[] = [];
  const bars = spans.map(({ session, a, b }) => {
    let lane = laneEnds.findIndex((end) => end <= a);
    if (lane < 0) lane = laneEnds.length;
    laneEnds[lane] = b;
    return { session, x: ((a - t0) / total) * 100, w: ((b - a) / total) * 100, lane };
  });
  const hours = total / 60;
  const step = hours <= 8 ? 1 : hours <= 16 ? 2 : 3;
  const ticks: NightTick[] = [];
  for (let h = Math.ceil(t0 / 60 / step) * step; h * 60 <= t1; h += step) ticks.push({ x: ((h * 60 - t0) / total) * 100, label: clock(h * 60) });
  return { bars, ticks, lanes: Math.max(1, laneEnds.length) };
}

/** "Fri 19 Jun" splits into the weekday and the date that follows; a label without a weekday has none. */
export function splitDate(label: string): [string, string] {
  const m = /^([A-Za-z]{3,9}),?\s+(\d.*)$/.exec(label.trim());
  return m ? [m[1]!, m[2]!] : ["", label.trim()];
}
