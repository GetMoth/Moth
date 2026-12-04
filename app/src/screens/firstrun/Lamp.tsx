import type { FirstRunLamp } from "../../bindings/FirstRunLamp";
import { Button } from "../../components/Button";
import { Icon } from "../../components/Icon";
import { MarkProgress } from "../../fx/MarkProgress";

export function Lamp({ lamp, busy, onRetry }: { lamp: FirstRunLamp; busy: boolean; onRetry: (scope: string) => void }) {
  const failed = lamp.state === "failed";
  return (
    <div className="fr-lamp" data-state={lamp.state}>
      <MarkProgress size={46} dim={failed} value={lamp.share ?? undefined} label={lamp.name} progress={failed || lamp.state === "done" ? undefined : lamp.head.join("")} />
      <span className="fr-lamp-text">
        <span className="fr-lamp-h">
          {lamp.head.map((part, i) =>
            i % 2 === 0 ? (
              part
            ) : (
              <span key={i} className={i === 1 ? "fr-lamp-num" : "fr-lamp-of"}>
                {part}
              </span>
            ),
          )}
        </span>
        <span className="fr-lamp-line" role="status">
          {lamp.line_done && <Icon name="check" />}
          {lamp.line}
        </span>
      </span>
      {failed && lamp.retry_label && lamp.retry_scope && (
        <Button size="sm" variant="secondary" disabled={busy} onClick={() => onRetry(lamp.retry_scope as string)}>
          {lamp.retry_label}
        </Button>
      )}
    </div>
  );
}
