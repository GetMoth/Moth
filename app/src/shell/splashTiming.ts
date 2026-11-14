export const SPLASH_KEY = "moth.splash";

export function splashTimings(reduced: boolean): { fadeAt: number; endAt: number } {
  return reduced ? { fadeAt: 900, endAt: 1500 } : { fadeAt: 2700, endAt: 3400 };
}

export function shouldShowSplash(): boolean {
  try {
    if (sessionStorage.getItem(SPLASH_KEY)) return false;
    sessionStorage.setItem(SPLASH_KEY, "1");
  } catch {
    return false;
  }
  return true;
}
