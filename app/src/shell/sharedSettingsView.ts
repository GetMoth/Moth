import type { MothApi } from "../api/MothApi";
import type { SettingsView } from "../bindings/SettingsView";

const inFlight = new WeakMap<MothApi, Map<number, Promise<SettingsView>>>();

export function sharedSettingsView(api: MothApi, revision: number): Promise<SettingsView> {
  let byRevision = inFlight.get(api);
  if (!byRevision) {
    byRevision = new Map();
    inFlight.set(api, byRevision);
  }
  const pending = byRevision.get(revision);
  if (pending) return pending;
  const forget = () => {
    if (byRevision.get(revision) === request) byRevision.delete(revision);
  };
  const request = api.getSettingsView();
  byRevision.set(revision, request);
  request.then(forget, forget);
  return request;
}

export function sameJson<T>(prev: T, next: T): T {
  return prev === next || JSON.stringify(prev) === JSON.stringify(next) ? prev : next;
}
