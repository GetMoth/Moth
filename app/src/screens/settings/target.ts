import type { DetailTarget } from "./detailContext";

let wanted: string | null = null;
let wantedDetail: DetailTarget | null = null;
let lastGroup: string | null = null;

/** "Change what's shown" opens Settings at a section; the screen opens its group and scrolls there once its view has loaded. */
export function wantSection(id: string | null) {
  wanted = id;
}

export function peekSection(): string | null {
  return wanted;
}

export function takeSection(): string | null {
  const id = wanted;
  wanted = null;
  return id;
}

export function wantDetail(detail: DetailTarget | null) {
  wantedDetail = detail;
}

export function peekDetail(): DetailTarget | null {
  return wantedDetail;
}

export function takeDetail(): DetailTarget | null {
  const d = wantedDetail;
  wantedDetail = null;
  return d;
}

/** The Settings group shown last, so coming back to Settings lands where you were (for this run of the app). */
export function rememberGroup(id: string) {
  lastGroup = id;
}

export function rememberedGroup(): string | null {
  return lastGroup;
}

const rows = new Map<string, string>();

/** The row that last had focus in a Settings group, so entering the group from the list lands there (TV mode). */
export function rememberRow(group: string, key: string) {
  rows.set(group, key);
}

export function rememberedRow(group: string): string | undefined {
  return rows.get(group);
}

/** Tests start every render on Stores, the group most of them exercise (the rail itself starts on Profile). */
export function forgetSettingsGroup() {
  wanted = null;
  wantedDetail = null;
  lastGroup = "stores";
  rows.clear();
}
