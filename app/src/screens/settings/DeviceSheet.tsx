import { useState } from "react";
import type { SyncDevice } from "../../bindings/SyncDevice";
import { Button } from "../../components/Button";
import { Input } from "../../components/Input";
import { SideSheet } from "../../components/SideSheet";
import { useLayer } from "../../shell/context";
import { t } from "../../i18n/t";

export function DeviceSheet({ device, onClose, onRename, onForget }: { device: SyncDevice; onClose: () => void; onRename: (name: string) => Promise<string | null>; onForget: () => void }) {
  const [name, setName] = useState(device.name);
  const [error, setError] = useState<string | null>(null);
  useLayer("sheet", true, onClose);
  return (
    <SideSheet label={device.name} onClose={onClose}>
      <h2 className="ss-sheet-title">{device.name}</h2>
      <div className="st-row">
        <Input label={t("Name")} value={name} onChange={(e) => setName(e.target.value)} />
        <Button
          size="sm"
          variant="secondary"
          disabled={!name.trim() || name.trim() === device.name}
          onClick={() => void onRename(name).then(setError)}
        >
          {t("Rename")}
        </Button>
      </div>
      {error && <p role="alert" className="st-row-sub">{error}</p>}
      <dl className="ss-facts">
        {device.facts.map((f) => (
          <div key={f.label} className="ss-fact">
            <dt className="st-row-sub">{f.label}</dt>
            <dd>{f.value}</dd>
          </div>
        ))}
      </dl>
      {device.note && <p className="st-row-sub" role="note">{device.note}</p>}
      {device.forget && (
        <Button variant="secondary" onClick={onForget}>
          {device.forget.label}
        </Button>
      )}
    </SideSheet>
  );
}
