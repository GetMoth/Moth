import { useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { DecisionsView } from "../bindings/DecisionsView";
import type { DeviceEntry } from "../bindings/DeviceEntry";
import type { SyncStatusView } from "../bindings/SyncStatusView";
import type { SettingsView } from "../bindings/SettingsView";
import { DecisionSheet } from "./DecisionSheet";
import { NeedsDecision } from "./decisionParts";
import { openWhenLoaded } from "./lazyLoad";
import { wantSection } from "../screens/settings/target";
import { useInboxItems, useShell, type InboxItem } from "./context";
import { useSyncFix } from "./useSyncFix";
import { t } from "../i18n/t";
import { sameJson, sharedSettingsView } from "./sharedSettingsView";

const POLL_MS = 60_000;

/**
 * Device problems in Needs you, since Settings only holds setup: sessions two devices both recorded (on the game's
 * card when one game, in a sheet when two), a device whose clock is off, and a sync folder or sync that stopped.
 */
export function useDeviceInbox() {
  const api = useApi();
  const { revision, go, openGame } = useShell();
  const [twins, setTwins] = useState<DecisionsView | null>(null);
  const [status, setStatus] = useState<SyncStatusView | null>(null);
  const [clocks, setClocks] = useState<DeviceEntry[]>([]);
  const [fixOpen, setFixOpen] = useState<string | null>(null);
  const [sheet, setSheet] = useState(false);
  const fix = useSyncFix();

  useEffect(() => {
    let live = true;
    const ask = (settings: () => Promise<SettingsView>) => {
      api.getSessionTwins().then((v) => live && setTwins((prev) => sameJson(prev, v)), () => undefined);
      api.getSyncStatus().then((v) => live && setStatus((prev) => sameJson(prev, v)), () => undefined);
      settings().then((v) => live && setClocks((prev) => sameJson(prev, v.devices.rows.filter((d) => d.clock_hint))), () => undefined);
    };
    ask(() => sharedSettingsView(api, revision));
    const timer = setInterval(() => void (document.hidden ? undefined : ask(() => api.getSettingsView())), POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [api, revision]);

  const items = useMemo<InboxItem[]>(() => {
    const openSync = () => {
      wantSection("sync");
      go("settings");
    };
    const out: InboxItem[] = (twins?.rows ?? []).map((row) => ({
      id: `twin:${row.key}`,
      kind: twins?.heading ?? "",
      icon: "copy-simple",
      title: row.title,
      sub: row.diff,
      actions: [{ id: "open", label: t("Open"), icon: "arrow-right", primary: true, run: () => (row.covers.length === 1 && row.covers[0] ? openGame(row.covers[0]) : openWhenLoaded([NeedsDecision], () => setSheet(true))) }],
    }));
    for (const d of clocks) {
      const hint = d.clock_hint;
      if (!hint) continue;
      const shown = fixOpen === d.id;
      out.push({ id: `clock:${d.id}`, kind: t("Device clock"), icon: "clock", title: d.name, sub: shown ? hint.fix : hint.text, actions: shown ? [] : [{ id: "fix", label: hint.fix_label, icon: "wrench", run: () => setFixOpen(d.id) }] });
    }
    const problems = status?.last_problems;
    if (problems && problems.failures.length > 0) {
      out.push({
        id: "sync-problems",
        kind: t("Sync"),
        icon: "warning-circle",
        title: problems.title,
        sub: t("{} · stays here until a sync goes through", problems.when),
        rows: problems.failures.map((f, i) => ({
          id: `${f.step}:${f.reason}:${f.device ?? i}`,
          chip: f.chip.label,
          label: (f.device && status.devices.find((d) => d.id === f.device)?.name) || f.via_label,
          text: f.text,
          action: f.fix && { id: f.fix.action, label: f.fix.label, icon: fix.icon(f), run: () => fix.run(f) },
        })),
        actions: [
          { id: "open", label: t("Open Sync"), icon: "arrow-right", run: openSync },
        ],
      });
    }
    const notice = status?.ways.folder?.notice;
    if (notice) out.push({ id: "sync-folder", kind: t("Sync"), icon: "warning-circle", title: notice.title, sub: notice.text, actions: [{ id: "open", label: t("Open Sync"), icon: "arrow-right", run: openSync }] });
    if (status?.status === "paused") out.push({ id: "sync-paused", kind: t("Sync"), icon: "warning-circle", title: status.title, sub: status.sub, actions: [{ id: "open", label: t("Open Sync"), icon: "arrow-right", run: openSync }] });
    return out;
  }, [twins, clocks, status, fixOpen, go, openGame, fix]);

  useInboxItems("devices", items);
  return sheet && twins ? <DecisionSheet label={twins.heading} onClose={() => setSheet(false)} /> : null;
}
