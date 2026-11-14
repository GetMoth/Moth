/** DEV only: `?stress=1` turns every hours figure in a fixture view into 999h, to look at the widest numbers. */
export function stressed<T>(view: T): T {
  if (typeof location === "undefined" || !new URLSearchParams(location.search).get("stress")) return view;
  return JSON.parse(JSON.stringify(view).replace(/\b\d{1,3}h\b/g, "999h")) as T;
}
