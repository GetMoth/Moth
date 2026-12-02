import { useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { cx } from "./cx";
import { useExitGhost } from "./useExitGhost";
import { useFocusTrap } from "./useFocusTrap";

export type SideSheetProps = {
  label: string;
  onClose: () => void;
  children: ReactNode;
  /** Fills the screen instead of a 500 px panel (the game card on a TV). */
  full?: boolean;
};

export function SideSheet({ label, onClose, children, full = false }: SideSheetProps) {
  const ref = useRef<HTMLDivElement>(null);
  const back = useRef<HTMLDivElement>(null);
  useFocusTrap(ref, onClose, 0);
  useExitGhost(ref, full ? [{ opacity: 1 }, { opacity: 0 }] : [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateX(32px)" }]);
  useExitGhost(back, [{ opacity: 1 }, { opacity: 0 }]);

  return createPortal(
    <>
      {!full && <div ref={back} className="m-sheet-backdrop" onClick={onClose} />}
      <div ref={ref} className={cx("m-sheet", full && "m-sheet-full")} role="dialog" aria-modal="true" aria-label={label} tabIndex={-1}>
        <div className="m-sheet-wash" />
        <div className="m-sheet-body">{children}</div>
      </div>
    </>,
    document.body,
  );
}
