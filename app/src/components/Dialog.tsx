import { useContext, useEffect, useId, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Button } from "./Button";
import { ShellContext } from "../shell/context";
import { cx } from "./cx";
import { useExitGhost } from "./useExitGhost";
import { useFocusTrap } from "./useFocusTrap";

export type DialogProps = {
  title: string;
  onClose: () => void;
  children?: ReactNode;
  actions?: ReactNode;
  dismissOnBackdrop?: boolean;
  className?: string;
  kicker?: string;
  /** Label for a top-right close button; none when omitted. */
  closeLabel?: string;
  hideTitle?: boolean;
  alert?: boolean;
  /** Content above the title row (the public page's top bar). */
  top?: ReactNode;
};

type Register = (id: "dialog", close: () => void) => () => void;
const held = new Set<object>();
let release: (() => void) | null = null;

/** While any plain dialog is open the shell sees one `dialog` layer, so global shortcuts, page controls and prompts step aside (Esc is the focus trap's). */
function holdDialogLayer(register: Register, token: object) {
  held.add(token);
  release ??= register("dialog", () => {});
  return () => {
    held.delete(token);
    if (held.size === 0) {
      release?.();
      release = null;
    }
  };
}

export function Dialog({ title, onClose, children, actions, dismissOnBackdrop = true, className, kicker, closeLabel, hideTitle, alert, top }: DialogProps) {
  const ref = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const back = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, onClose);
  useExitGhost(back, [{ opacity: 1 }, { opacity: 0 }]);
  const register = useContext(ShellContext)?.layers.register;
  useEffect(() => (register ? holdDialogLayer(register, ref) : undefined), [register]);

  return createPortal(
    <div ref={back} className="dialog-backdrop" onMouseDown={(e) => dismissOnBackdrop && e.target === e.currentTarget && onClose()}>
      <div ref={ref} className={cx("dialog", className)} role={alert ? "alertdialog" : "dialog"} aria-modal="true" aria-labelledby={titleId} tabIndex={-1}>
        {top}
        <div className="dialog-head">
          <div className={cx(hideTitle && "m-sr-only")}>
            {kicker && <div className="dialog-kicker">{kicker}</div>}
            <div id={titleId} className="dialog-title">
              {title}
            </div>
          </div>
          {closeLabel && <Button variant="ghost" iconOnly icon="x" aria-label={closeLabel} onClick={onClose} />}
        </div>
        {children && <div className="dialog-body">{children}</div>}
        {actions && <div className="dialog-actions">{actions}</div>}
      </div>
    </div>,
    document.body,
  );
}
