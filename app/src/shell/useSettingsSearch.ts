import { useEffect, useMemo, useState } from "react";
import { useApi } from "../api";
import type { SettingsView } from "../bindings/SettingsView";
import { buildSettingsIndex, filterSettingsIndex, type SettingsEntry } from "../screens/settings/settingsIndex";
import { useShell, type Command } from "./context";
import { VIEW_KEYS, cachedView, rememberView } from "./viewCache";
import { t } from "../i18n/t";

/** Loads SettingsView lazily once a non-empty CommandPalette query is typed and exposes matching Settings entries as commands. */
export function useSettingsCommands(query: string, open: (entry: SettingsEntry) => void): Command[] {
  const api = useApi();
  const { revision } = useShell();
  const active = query.trim().length > 0;
  const cached = cachedView<SettingsView>(api, VIEW_KEYS.settings);
  const fresh = cached !== null && (cached.revision !== undefined ? cached.revision === revision : revision === 0);
  const [loaded, setLoaded] = useState<{ revision: number; view: SettingsView } | null>(null);

  useEffect(() => {
    if (!active || fresh) return;
    let live = true;
    api.getSettingsView().then(
      (v) => {
        const current = cachedView<SettingsView>(api, VIEW_KEYS.settings)?.revision;
        if (current === undefined || current <= revision) rememberView(api, VIEW_KEYS.settings, v, undefined, revision);
        if (live) setLoaded({ revision, view: v });
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [api, revision, fresh, active]);

  const view = loaded && loaded.revision === revision ? loaded.view : (cached?.view ?? loaded?.view ?? null);
  const index = useMemo(() => (view ? buildSettingsIndex(view) : []), [view]);

  return useMemo(() => {
    if (!active || index.length === 0) return [];
    return filterSettingsIndex(index, query)
      .slice(0, 8)
      .map((entry) => ({
        id: `setting-${entry.id}`,
        label: entry.label,
        sub: entry.label === entry.groupTitle ? t("Settings") : `${t("Settings")} · ${entry.groupTitle}`,
        icon: entry.icon,
        run: () => open(entry),
      }));
  }, [active, index, query, open]);
}
