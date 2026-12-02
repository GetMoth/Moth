export type Layout = {
  w: number;
  mobile: boolean;
  desk: boolean;
  wordmark: boolean;
  pillWide: boolean;
  search: boolean;
  gear: boolean;
  twoCol: boolean;
  mainMax: string;
  mainPad: string;
};

const GAP = 9;
const SLACK = 0;
const FIXED = 455;
const GEAR = 40;
const WORDMARK = 60;
const SEARCH = { icon: 42, label: 145 };
const PILL = { named: 220, bare: 127 };

export function mainPad(w: number): number {
  return Math.min(56, Math.max(16, Math.round(w * 0.04)));
}

type Fit = Pick<Layout, "wordmark" | "desk" | "pillWide" | "search" | "gear">;

const flag = (on: boolean, w: number) => (on ? w : 0);

export function headerNeeds(l: Fit, pill: boolean): number {
  const kids = 6 + Number(l.search) + Number(l.gear) + Number(pill);
  const searchW = l.desk ? SEARCH.label : SEARCH.icon;
  const pillW = l.pillWide ? PILL.named : PILL.bare;
  const widths = [flag(l.gear, GEAR), flag(l.search, searchW), flag(pill, pillW), flag(l.wordmark, WORDMARK)];
  return FIXED + widths.reduce((a, b) => a + b, 0) + GAP * (kids - 1) + SLACK;
}

export function layoutFor(w: number, pill = false): Layout {
  const mobile = w < 720;
  const l: Layout = {
    w,
    mobile,
    desk: w >= 1180,
    wordmark: w >= 1100,
    pillWide: w >= 1240,
    search: !mobile,
    gear: !mobile,
    twoCol: w >= 2000,
    mainMax: w >= 1800 ? `${Math.round(w * 0.92)}px` : "1480px",
    mainPad: `${mainPad(w)}px`,
  };
  if (mobile || !pill) return l;
  const room = w - 2 * mainPad(w);
  const drops: Array<keyof Pick<Layout, "pillWide" | "search" | "gear">> = ["pillWide", "search", "gear"];
  for (const d of drops) {
    if (headerNeeds(l, true) <= room) break;
    l[d] = false;
  }
  return l;
}
