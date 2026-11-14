import type { DevicesSection } from "../../bindings/DevicesSection";
import type { ShareSection } from "../../bindings/ShareSection";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { useDeviceRows } from "./DeviceRows";
import { Section } from "./Section";


/** Settings > Devices: this device and the ones paired, Pair a device, and one row that opens Sync. Issues go to Needs you. */
export function Devices({ section, onOpenStatus, onPair }: { section: DevicesSection; onOpenStatus: () => void; onPair: () => void }) {
  const { rows, summary, error } = useDeviceRows({ syncTitle: section.sync_title, onOpenSync: onOpenStatus });
  return (
    <>
      <Section head={section.head}>
        {rows}
        {error && <p role="alert" className="st-row-sub">{error}</p>}
        <div className="st-row-actions st-devices-foot">
          <Button size="sm" variant="secondary" icon="plus" onClick={onPair}>
            {section.pair_label}
          </Button>
        </div>
      </Section>
      <Section head={{ id: "device-sync", title: section.sync_title, description: "" }}>{summary}</Section>
    </>
  );
}

export function Share({ section, onPick }: { section: ShareSection; onPick: (key: string, value: string) => void }) {
  return (
    <Section head={section.head}>
      <div className="st-chips">
        {section.toggles.map((t) => (
          <button key={t.key} type="button" className="st-chip" aria-pressed={t.on} onClick={() => onPick(t.key, t.on ? "off" : "on")}>
            <Icon name={t.icon} size={16} />
            {t.label}
          </button>
        ))}
      </div>
    </Section>
  );
}
