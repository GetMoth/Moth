import { useEffect, useState } from "react";
import { useApi } from "../../api";
import type { ProtonStatus } from "../../bindings/ProtonStatus";
import { Button } from "../../components/Button";
import { useShell } from "../../shell/context";

/** Settings → Tracking, Linux only: one status line about Windows games, no settings (Phase 14c). */
export function ProtonRow() {
  const api = useApi();
  const { openDialog } = useShell();
  const [status, setStatus] = useState<ProtonStatus | null>(null);
  useEffect(() => {
    api.getProtonStatus().then(setStatus, () => setStatus(null));
  }, [api]);
  if (!status) return null;
  return (
    <div className="st-row" data-testid="proton-row">
      <span className="st-row-text">
        <span className="st-row-label">{status.line}</span>
      </span>
      <Button size="sm" variant={status.ok ? "ghost" : "secondary"} onClick={() => openDialog({ kind: "winsupport" })}>
        {status.action}
      </Button>
    </div>
  );
}
