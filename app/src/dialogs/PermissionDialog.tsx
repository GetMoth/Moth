import type { PermissionView } from "../bindings/PermissionView";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { Icon } from "../components/Icon";

export type PermissionDialogProps = { view: PermissionView; onAllow: () => void; onLater: () => void };

export function PermissionDialog({ view, onAllow, onLater }: PermissionDialogProps) {
  return (
    <Dialog
      title={view.title}
      onClose={onLater}
      className="np-dialog"
      top={
        <span className="np-icon">
          <Icon name="bell-ringing" />
        </span>
      }
      actions={
        <>
          <Button variant="ghost" onClick={onLater}>
            {view.not_now}
          </Button>
          <Button variant="primary" onClick={onAllow}>
            {view.allow}
          </Button>
        </>
      }
    >
      <div className="np-body">
        <p>{view.why}</p>
        <ul>
          {view.kinds.map((k) => (
            <li key={k.text}>
              <Icon name={k.icon} />
              {k.text}
            </li>
          ))}
        </ul>
        <p className="np-note">{view.note}</p>
      </div>
    </Dialog>
  );
}
