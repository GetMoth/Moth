import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { SettingsView } from "../../bindings/SettingsView";
import { Button } from "../../components/Button";
import { useShell } from "../../shell/context";
import { useOverlays } from "../../shell/overlayContext";
import { t } from "../../i18n/t";
import { Section } from "./Section";
import { setupItems, type SetupItem } from "./setupItems";
import { wantSection } from "./target";

type Loaded = { folderMissing: boolean | null; notifications: "unasked" | "granted" | "denied" | null; priceKeySaved: boolean | null };

function useLoaded(view: SettingsView): Loaded {
  const api = useApi();
  const { revision } = useShell();
  const [loaded, setLoaded] = useState<Loaded>({ folderMissing: null, notifications: null, priceKeySaved: null });
  useEffect(() => {
    let live = true;
    const set = (patch: Partial<Loaded>) => live && setLoaded((l) => ({ ...l, ...patch }));
    api.getSyncStatus().then((s) => set({ folderMissing: !!s.ways.folder && !s.ways.folder.on }), () => undefined);
    api.getPermissionView({ kind: "settings" }).then((p) => set({ notifications: p.state }), () => undefined);
    if (!view.phone) api.getPricesSetup().then((p) => set({ priceKeySaved: p.key_saved }), () => undefined);
    return () => {
      live = false;
    };
  }, [api, view, revision]);
  return loaded;
}

export function SetupCard({ view, onChanged }: { view: SettingsView; onChanged: () => void }) {
  const shell = useShell();
  const overlays = useOverlays();
  const loaded = useLoaded(view);
  const items = setupItems({ phone: view.phone, bannerShown: !!view.banner, stores: view.stores.rows, devices: view.devices.rows, ...loaded });
  if (items.length === 0) return null;
  const run = (item: SetupItem) => {
    if (item.target.kind === "allow") return void overlays.ensureNotifications({ kind: "settings" }).then(onChanged);
    wantSection(item.target.section);
    shell.go("settings", { tab: item.target.tab });
  };
  return (
    <Section head={{ id: "setup", title: t("Setup") }}>
      {items.map((item) => (
        <div key={item.id} className="st-row st-setup-row" data-setup={item.id}>
          <span className="st-row-text">
            <span className="st-row-head">
              <span className="st-row-label">{item.reason}</span>
              {item.optional && <span className="st-keyfield-tag">{t("Optional")}</span>}
            </span>
          </span>
          <Button size="sm" variant="secondary" onClick={() => run(item)}>
            {item.cta}
          </Button>
        </div>
      ))}
    </Section>
  );
}
