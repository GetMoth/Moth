import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Button } from "./Button";
import { ToastActionContext, ToastContext, ToastOfferContext, ToastUndoContext, type ToastAction, type ToastFn, type ToastOptions } from "./toast-context";
import { t } from "../i18n/t";

export const TOAST_MS = 6000;

export type ToastViewProps = {
  message: string;
  onUndo?: () => void;
  action?: ToastAction;
  onDismiss: () => void;
};

export function ToastView({ message, onUndo, action, onDismiss }: ToastViewProps) {
  return (
    <div role="status" className="m-toast">
      <span>{message}</span>
      {action && (
        <Button variant="ghost" style={{ padding: "4px 8px" }} onClick={action.run}>
          {action.label}
        </Button>
      )}
      {onUndo && (
        <Button variant="ghost" style={{ padding: "4px 8px" }} onClick={onUndo}>
          {t("Undo")}
        </Button>
      )}
      <Button variant="ghost" iconOnly icon="x" size="xs" aria-label={t("Dismiss")} style={{ color: "var(--color-neutral-400)" }} onClick={onDismiss} />
    </div>
  );
}

type Active = {
  id: number;
  message: string;
  undo?: ToastOptions["undo"];
  action?: ToastAction;
};

export function ToastProvider({ children }: { children: ReactNode }) {
  const [active, setActive] = useState<Active | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const counter = useRef(0);
  const current = useRef<Active | null>(null);

  const dismiss = useCallback(() => {
    clearTimeout(timer.current);
    current.current = null;
    setActive(null);
  }, []);

  const toast = useCallback<ToastFn>((message, options) => {
    clearTimeout(timer.current);
    counter.current += 1;
    const next: Active = {
      id: counter.current,
      message,
      undo: options?.undo,
      action: options?.action,
    };
    current.current = next;
    setActive(next);
    timer.current = setTimeout(() => {
      current.current = null;
      setActive(null);
    }, options?.ms ?? TOAST_MS);
  }, []);

  const undoShowing = useCallback(() => {
    const undo = current.current?.undo;
    if (!undo) return false;
    dismiss();
    undo();
    return true;
  }, [dismiss]);

  const actionShowing = useCallback(() => {
    const run = current.current?.action?.run;
    if (!run) return false;
    dismiss();
    run();
    return true;
  }, [dismiss]);

  useEffect(() => () => clearTimeout(timer.current), []);

  const undo = active?.undo;
  const action = active?.action;
  const offer = useMemo(() => ({ undo: !!undo, action: action?.label ?? null }), [undo, action?.label]);
  return (
    <ToastContext.Provider value={toast}>
      <ToastUndoContext.Provider value={undoShowing}>
        <ToastActionContext.Provider value={actionShowing}>
        <ToastOfferContext.Provider value={offer}>
        {children}
        {active &&
          createPortal(
            <ToastView
              key={active.id}
              message={active.message}
              onUndo={
                undo &&
                (() => {
                  dismiss();
                  undo();
                })
              }
              action={
                action && {
                  label: action.label,
                  run: () => {
                    dismiss();
                    action.run();
                  },
                }
              }
              onDismiss={dismiss}
            />,
            document.body,
          )}
        </ToastOfferContext.Provider>
        </ToastActionContext.Provider>
      </ToastUndoContext.Provider>
    </ToastContext.Provider>
  );
}
