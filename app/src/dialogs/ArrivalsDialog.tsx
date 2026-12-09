import type { ArrivalPrompt } from "../bindings/ArrivalPrompt";
import type { ArrivalVerdict } from "../bindings/ArrivalVerdict";
import { Button } from "../components/Button";
import { Dialog } from "../components/Dialog";
import { useLayer } from "../shell/context";

export type ArrivalsDialogProps = { prompt: ArrivalPrompt; busy: boolean; onAnswer: (verdict: ArrivalVerdict) => void; onLater: () => void };

export function ArrivalsDialog({ prompt, busy, onAnswer, onLater }: ArrivalsDialogProps) {
  useLayer("finish", true, onLater);
  return (
    <Dialog
      title={prompt.title}
      onClose={onLater}
      dismissOnBackdrop={false}
      className="dg-arrivals"
      actions={
        <>
          <Button variant="ghost" autoFocus onClick={onLater} disabled={busy}>
            {prompt.later_label}
          </Button>
          <Button variant="secondary" onClick={() => onAnswer("before")} disabled={busy}>
            {prompt.before_label}
          </Button>
          <Button variant="primary" onClick={() => onAnswer("bought")} disabled={busy}>
            {prompt.bought_label}
          </Button>
        </>
      }
    >
      <p>{prompt.body}</p>
    </Dialog>
  );
}
