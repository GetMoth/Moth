import type { SyncStrip } from "../bindings/SyncStrip";
import { Button } from "../components/Button";
import { Icon } from "../components/Icon";
import { wantSection } from "../screens/settings/target";
import { useShell } from "./context";

/**
 * Shown while paired devices run versions that cannot read each other (`moth_core::sync_compat::strip`): on the
 * older device "Update Moth to keep syncing with <device>", on the newer one "<device> needs an update". No
 * dismiss: it goes when the versions match. The button (to Settings > About) only appears where this device can update.
 */
export function SyncCompatStrip({ strip }: { strip: SyncStrip }) {
  const { go } = useShell();
  return (
    <div className="m-repair m-sync-strip" role="status" data-testid="sync-strip" data-side={strip.update_here ? "here" : "there"}>
      <Icon name="arrows-clockwise" size={18} />
      <span className="m-repair-text">
        <strong>{strip.text}</strong>
        <span>{strip.sub}</span>
      </span>
      {strip.action && (
        <Button size="sm" variant="secondary" onClick={() => (wantSection("about"), go("settings", { tab: "about" }))}>
          {strip.action}
        </Button>
      )}
    </div>
  );
}
