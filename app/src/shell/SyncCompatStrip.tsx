import type { SyncStrip } from "../bindings/SyncStrip";
import { Button } from "../components/Button";
import { Icon } from "../components/Icon";
import { wantSection } from "../screens/settings/target";
import { useShell } from "./context";

/** Shown while this device's sync is older than the manifest's `min_sync_version`. No dismiss: it goes when Moth is updated. */
export function SyncCompatStrip({ strip }: { strip: SyncStrip }) {
  const { go } = useShell();
  return (
    <div className="m-repair m-sync-strip" role="status" data-testid="sync-strip">
      <Icon name="arrows-clockwise" size={18} />
      <span className="m-repair-text">
        <strong>{strip.text}</strong>
      </span>
      <Button size="sm" variant="secondary" onClick={() => (wantSection("about"), go("settings", { tab: "about" }))}>
        {strip.action}
      </Button>
    </div>
  );
}
