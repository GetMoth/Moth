import { createContext, useContext } from "react";

/** `action`: one more button besides Undo, such as "Use a timer instead" after a failed start. */
export type ToastAction = { label: string; run: () => void };
export type ToastOptions = { undo?: () => void; action?: ToastAction; ms?: number };
export type ToastFn = (message: string, options?: ToastOptions) => void;

export const ToastContext = createContext<ToastFn | null>(null);

/** Runs the Undo of the toast that is showing; answers false when none carries one. */
export type ToastUndo = () => boolean;

export const ToastUndoContext = createContext<ToastUndo>(() => false);

export function useToastUndo(): ToastUndo {
  return useContext(ToastUndoContext);
}

export function useToast(): ToastFn {
  const fn = useContext(ToastContext);
  if (!fn) throw new Error("useToast needs a <ToastProvider>.");
  return fn;
}

/** Runs the extra action of the toast that is showing; answers false when none carries one. */
export type ToastActionRun = () => boolean;

export const ToastActionContext = createContext<ToastActionRun>(() => false);

export function useToastAction(): ToastActionRun {
  return useContext(ToastActionContext);
}

/** What the toast on screen offers, so the controller bar can name View and X while it shows. */
export type ToastOffer = { undo: boolean; action: string | null };

export const ToastOfferContext = createContext<ToastOffer>({ undo: false, action: null });

export function useToastOffer(): ToastOffer {
  return useContext(ToastOfferContext);
}
