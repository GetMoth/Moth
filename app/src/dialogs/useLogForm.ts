import { useMemo, useState } from "react";
import type { LogSession } from "../bindings/LogSession";
import type { LogSessionView } from "../bindings/LogSessionView";

export type LogForm = {
  appid: string;
  day: string;
  from: string;
  minutes: string;
  store: string;
  device: string;
  kind: string;
};

export function initialForm(view: LogSessionView, appid?: string): LogForm {
  const chosen = view.games.find((g) => g.appid === appid) ?? view.games.find((g) => g.appid === view.default_appid) ?? view.games[0];
  return {
    appid: chosen?.appid ?? "",
    day: view.default_day,
    from: view.default_from,
    minutes: String(view.default_minutes),
    store: view.default_store,
    device: chosen?.devices[0] ?? chosen?.default_device ?? view.devices[0]?.value ?? "",
    kind: view.kinds[0]?.key ?? "manual",
  };
}

export function useLogForm(view: LogSessionView, appid?: string) {
  const [form, setForm] = useState<LogForm>(() => initialForm(view, appid));
  const set = (patch: Partial<LogForm>) => setForm((f) => ({ ...f, ...patch }));
  const pickGame = (id: string) => set({ appid: id, device: view.games.find((g) => g.appid === id)?.devices[0] ?? form.device });
  const minutes = Number(form.minutes);
  const valid = useMemo(() => form.appid !== "" && form.from !== "" && Number.isFinite(minutes) && minutes >= view.min_minutes, [form.appid, form.from, minutes, view.min_minutes]);
  const entry = (endsNow = false): LogSession => ({ appid: form.appid, day: form.day, from: form.from, minutes, store: form.store, device: form.device, kind: form.kind, ends_now: endsNow });
  return { form, set, pickGame, valid, entry };
}
